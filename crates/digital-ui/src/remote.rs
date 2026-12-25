//! Remote control TCP server (GUI-10), ported from Digital's
//! `DigitalRemoteInterface` / `RemoteSever` / `DigitalHandler`.
//!
//! Wire format: every request and response is a single Java
//! `DataInputStream.readUTF` / `DataOutputStream.writeUTF` frame — a 2-byte
//! big-endian unsigned byte length followed by Java "modified UTF-8" bytes
//! (U+0000 encoded as `C0 80`, supplementary characters as surrogate pairs,
//! no 4-byte sequences). One request per connection, matching the original
//! server; the connection is closed after the response.
//!
//! Commands (case-insensitive, split at the first `:`):
//! `step`, `clock`, `start:<file>`, `debug:<file>`, `run`, `stop`, `measure`.
//!
//! Responses:
//! - `ok` for commands without a payload (`start`, `debug`, `stop`, and
//!   `step`/`clock`/`run` when no program-counter address is available);
//! - `ok:<payload>` for `step`/`clock`/`run` (lower-case hex address, matching
//!   Java `Long.toHexString`) and `measure` (`{"signal":value,...}`, values are
//!   decimal 64-bit integers);
//! - any other text is an error message (for example `Command foo unknown!`,
//!   matching `msg_remoteUnknownCommand`, or `no model available`).
//!
//! The server is disabled by default (`RemoteConfig::default().enabled ==
//! false`) and binds to `127.0.0.1` unless `bind_all` is explicitly enabled.
//! Signal names in `measure` are JSON-escaped (the Java implementation
//! concatenates them raw); for ordinary names the output is identical.

use std::fmt;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Maximum payload size of one Java `writeUTF` frame (unsigned 16-bit length).
pub const MAX_UTF_BYTES: usize = 65_535;
/// Default remote-control port (matches Digital's `SETTINGS_REMOTE_PORT`).
pub const DEFAULT_REMOTE_PORT: u16 = 41114;
/// Per-connection read/write timeout so a silent client cannot block the server.
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub enum RemoteError {
    Io(std::io::Error),
    UnexpectedEof,
    InvalidUtf8(String),
    FrameTooLong(usize),
    Disabled,
    PortInUse(u16),
    Bind(String),
}

impl fmt::Display for RemoteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RemoteError::Io(e) => write!(f, "远程控制 I/O 错误：{e}"),
            RemoteError::UnexpectedEof => write!(f, "远程控制帧不完整（连接提前关闭）"),
            RemoteError::InvalidUtf8(detail) => {
                write!(f, "远程控制帧不是有效的 modified UTF-8：{detail}")
            }
            RemoteError::FrameTooLong(len) => {
                write!(f, "远程控制帧过长（{len} 字节，上限 {MAX_UTF_BYTES} 字节）")
            }
            RemoteError::Disabled => write!(f, "远程控制未启用"),
            RemoteError::PortInUse(port) => {
                write!(f, "远程端口 {port} 已被占用（是否已有另一个实例在运行？）")
            }
            RemoteError::Bind(detail) => write!(f, "无法启动远程控制服务器：{detail}"),
        }
    }
}

impl std::error::Error for RemoteError {}

impl From<std::io::Error> for RemoteError {
    fn from(e: std::io::Error) -> Self {
        RemoteError::Io(e)
    }
}

// ---------------------------------------------------------------------------
// Java modified UTF-8 and readUTF/writeUTF frames
// ---------------------------------------------------------------------------

/// Encodes text as Java modified UTF-8 (no 4-byte sequences; U+0000 is
/// `C0 80`; supplementary characters become UTF-16 surrogate pairs, each
/// encoded in 3 bytes).
pub fn encode_modified_utf8(text: &str) -> Result<Vec<u8>, RemoteError> {
    let mut out = Vec::with_capacity(text.len());
    for unit in text.encode_utf16() {
        match unit {
            0x0001..=0x007F => out.push(unit as u8),
            0x0000 | 0x0080..=0x07FF => {
                out.push(0xC0 | ((unit >> 6) as u8 & 0x1F));
                out.push(0x80 | (unit as u8 & 0x3F));
            }
            _ => {
                out.push(0xE0 | ((unit >> 12) as u8 & 0x0F));
                out.push(0x80 | ((unit >> 6) as u8 & 0x3F));
                out.push(0x80 | (unit as u8 & 0x3F));
            }
        }
    }
    if out.len() > MAX_UTF_BYTES {
        return Err(RemoteError::FrameTooLong(out.len()));
    }
    Ok(out)
}

/// Decodes Java modified UTF-8. Accepts the same byte sequences as Java's
/// `DataInputStream.readUTF` (including `C0 80` for U+0000 and a raw `00`
/// byte); rejects malformed sequences and unpaired surrogates.
pub fn decode_modified_utf8(bytes: &[u8]) -> Result<String, RemoteError> {
    let mut units: Vec<u16> = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        match b {
            0x00..=0x7F => {
                units.push(b as u16);
                i += 1;
            }
            0xC0..=0xDF => {
                if i + 1 >= bytes.len() {
                    return Err(RemoteError::InvalidUtf8("2 字节序列被截断".to_string()));
                }
                let b2 = bytes[i + 1];
                if b2 & 0xC0 != 0x80 {
                    return Err(RemoteError::InvalidUtf8(format!(
                        "2 字节序列的后续字节无效：{b2:#04x}"
                    )));
                }
                let unit = (((b & 0x1F) as u16) << 6) | ((b2 & 0x3F) as u16);
                units.push(unit);
                i += 2;
            }
            0xE0..=0xEF => {
                if i + 2 >= bytes.len() {
                    return Err(RemoteError::InvalidUtf8("3 字节序列被截断".to_string()));
                }
                let (b2, b3) = (bytes[i + 1], bytes[i + 2]);
                if b2 & 0xC0 != 0x80 || b3 & 0xC0 != 0x80 {
                    return Err(RemoteError::InvalidUtf8(format!(
                        "3 字节序列的后续字节无效：{b2:#04x} {b3:#04x}"
                    )));
                }
                let unit = (((b & 0x0F) as u16) << 12)
                    | (((b2 & 0x3F) as u16) << 6)
                    | ((b3 & 0x3F) as u16);
                units.push(unit);
                i += 3;
            }
            other => {
                return Err(RemoteError::InvalidUtf8(format!(
                    "非法起始字节：{other:#04x}"
                )));
            }
        }
    }

    let mut out = String::with_capacity(units.len());
    let mut idx = 0usize;
    while idx < units.len() {
        let unit = units[idx];
        if (0xD800..=0xDBFF).contains(&unit) {
            let Some(&low) = units.get(idx + 1) else {
                return Err(RemoteError::InvalidUtf8("高位代理项未配对".to_string()));
            };
            if !(0xDC00..=0xDFFF).contains(&low) {
                return Err(RemoteError::InvalidUtf8(
                    "高位代理项后不是低位代理项".to_string(),
                ));
            }
            let cp = 0x1_0000 + (((unit as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
            let ch = char::from_u32(cp)
                .ok_or_else(|| RemoteError::InvalidUtf8("代理项对超出 Unicode 范围".to_string()))?;
            out.push(ch);
            idx += 2;
        } else if (0xDC00..=0xDFFF).contains(&unit) {
            return Err(RemoteError::InvalidUtf8("孤立的低位代理项".to_string()));
        } else {
            out.push(char::from_u32(unit as u32).expect("non-surrogate BMP unit is a valid char"));
            idx += 1;
        }
    }
    Ok(out)
}

/// Writes one `DataOutputStream.writeUTF` frame: 2-byte big-endian length +
/// modified UTF-8 bytes.
pub fn write_utf<W: Write>(writer: &mut W, text: &str) -> Result<(), RemoteError> {
    let bytes = encode_modified_utf8(text)?;
    let len = bytes.len() as u16;
    writer.write_all(&len.to_be_bytes())?;
    writer.write_all(&bytes)?;
    writer.flush()?;
    Ok(())
}

/// Reads one `DataInputStream.readUTF` frame.
pub fn read_utf<R: Read>(reader: &mut R) -> Result<String, RemoteError> {
    let mut len_buf = [0u8; 2];
    match reader.read_exact(&mut len_buf) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
            return Err(RemoteError::UnexpectedEof);
        }
        Err(e) => return Err(RemoteError::Io(e)),
    }
    let len = u16::from_be_bytes(len_buf) as usize;
    let mut buf = vec![0u8; len];
    match reader.read_exact(&mut buf) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
            return Err(RemoteError::UnexpectedEof);
        }
        Err(e) => return Err(RemoteError::Io(e)),
    }
    decode_modified_utf8(&buf)
}

// ---------------------------------------------------------------------------
// Commands and responses
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteCommand {
    Step,
    Clock,
    Start(String),
    Debug(String),
    Run,
    Stop,
    Measure,
    Unknown(String),
}

/// Parses a request exactly like Java `DigitalHandler`: split at the first
/// `:`, lower-case the command, keep the rest (which may contain `:`) as args.
pub fn parse_command(request: &str) -> RemoteCommand {
    let (command, args) = match request.split_once(':') {
        Some((command, args)) => (command, Some(args)),
        None => (request, None),
    };
    match command.to_lowercase().as_str() {
        "step" => RemoteCommand::Step,
        "clock" => RemoteCommand::Clock,
        "start" => RemoteCommand::Start(args.unwrap_or("").to_string()),
        "debug" => RemoteCommand::Debug(args.unwrap_or("").to_string()),
        "run" => RemoteCommand::Run,
        "stop" => RemoteCommand::Stop,
        "measure" => RemoteCommand::Measure,
        _ => RemoteCommand::Unknown(command.to_lowercase()),
    }
}

/// Formats `measure` results as `{"name":value,...}` preserving signal order.
/// Signal names are JSON-escaped so the payload is always valid JSON.
pub fn format_measure_json(values: &[(String, i64)]) -> String {
    let mut out = String::from("{");
    for (i, (name, value)) in values.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('"');
        out.push_str(&escape_json(name));
        out.push_str("\":");
        out.push_str(&value.to_string());
    }
    out.push('}');
    out
}

fn escape_json(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Simulation operations exposed to remote clients. Implementations bridge to
/// the GUI/simulation thread; all methods may return a user-facing error text.
pub trait RemoteBackend: Send + Sync {
    /// Toggle the clock once (single step). Returns the program-counter address
    /// in lower-case hex when exactly one program counter exists.
    fn step(&self) -> Result<Option<String>, String>;
    /// Toggle the clock once. Returns the program-counter address, if any.
    fn clock(&self) -> Result<Option<String>, String>;
    /// Load `file` into program memory and start the model.
    fn start(&self, file: &str) -> Result<(), String>;
    /// Load `file` into program memory and start in debug mode.
    fn debug(&self, file: &str) -> Result<(), String>;
    /// Run until the next breakpoint. Returns the program-counter address.
    fn run(&self) -> Result<Option<String>, String>;
    /// Stop the model.
    fn stop(&self) -> Result<(), String>;
    /// Current signal values in registration order.
    fn measure(&self) -> Result<Vec<(String, i64)>, String>;
}

/// Handles one decoded request and returns the response text (without frame).
pub fn handle_request(backend: &dyn RemoteBackend, request: &str) -> String {
    let ok_or = |result: Result<Option<String>, String>| match result {
        Ok(Some(payload)) => format!("ok:{payload}"),
        Ok(None) => "ok".to_string(),
        Err(message) => message,
    };
    match parse_command(request) {
        RemoteCommand::Step => ok_or(backend.step()),
        RemoteCommand::Clock => ok_or(backend.clock()),
        RemoteCommand::Run => ok_or(backend.run()),
        RemoteCommand::Start(file) => {
            if file.is_empty() {
                "missing file argument".to_string()
            } else {
                match backend.start(&file) {
                    Ok(()) => "ok".to_string(),
                    Err(message) => message,
                }
            }
        }
        RemoteCommand::Debug(file) => {
            if file.is_empty() {
                "missing file argument".to_string()
            } else {
                match backend.debug(&file) {
                    Ok(()) => "ok".to_string(),
                    Err(message) => message,
                }
            }
        }
        RemoteCommand::Stop => match backend.stop() {
            Ok(()) => "ok".to_string(),
            Err(message) => message,
        },
        RemoteCommand::Measure => match backend.measure() {
            Ok(values) => format!("ok:{}", format_measure_json(&values)),
            Err(message) => message,
        },
        RemoteCommand::Unknown(command) => format!("Command {command} unknown!"),
    }
}

// ---------------------------------------------------------------------------
// TCP server
// ---------------------------------------------------------------------------

/// Remote-control settings. Disabled by default; loopback-only unless
/// `bind_all` is enabled (the original Digital listens on all interfaces).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteConfig {
    pub enabled: bool,
    pub port: u16,
    pub bind_all: bool,
}

impl Default for RemoteConfig {
    fn default() -> Self {
        RemoteConfig {
            enabled: false,
            port: DEFAULT_REMOTE_PORT,
            bind_all: false,
        }
    }
}

impl RemoteConfig {
    pub fn bind_addr(&self) -> SocketAddr {
        let ip = if self.bind_all {
            IpAddr::V4(Ipv4Addr::UNSPECIFIED)
        } else {
            IpAddr::V4(Ipv4Addr::LOCALHOST)
        };
        SocketAddr::new(ip, self.port)
    }
}

/// Running remote-control server. Stops its accept loop on [`Self::shutdown`]
/// or drop.
#[derive(Debug)]
pub struct RemoteServer {
    addr: SocketAddr,
    shutdown: Arc<AtomicBool>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl RemoteServer {
    /// Starts the server according to `config`. Returns [`RemoteError::Disabled`]
    /// when remote control is turned off and [`RemoteError::PortInUse`] when the
    /// port is already bound.
    pub fn start(
        config: &RemoteConfig,
        backend: Arc<dyn RemoteBackend>,
    ) -> Result<Self, RemoteError> {
        if !config.enabled {
            return Err(RemoteError::Disabled);
        }
        let addr = config.bind_addr();
        let listener = TcpListener::bind(addr).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AddrInUse {
                RemoteError::PortInUse(config.port)
            } else {
                RemoteError::Bind(format!("{addr}: {e}"))
            }
        })?;
        let local_addr = listener
            .local_addr()
            .map_err(|e| RemoteError::Bind(e.to_string()))?;
        listener
            .set_nonblocking(true)
            .map_err(|e| RemoteError::Bind(e.to_string()))?;
        let shutdown = Arc::new(AtomicBool::new(false));
        let shutdown_thread = Arc::clone(&shutdown);
        let thread = thread::Builder::new()
            .name("digital-rs-remote".to_string())
            .spawn(move || server_loop(listener, backend, shutdown_thread))
            .map_err(|e| RemoteError::Bind(e.to_string()))?;
        Ok(RemoteServer {
            addr: local_addr,
            shutdown,
            thread: Mutex::new(Some(thread)),
        })
    }

    /// Actual bound address (useful when `port` is 0 in tests).
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Stops the accept loop and waits for the server thread to exit.
    /// Safe to call from any thread and idempotent.
    pub fn shutdown(&self) {
        self.shutdown.store(true, Ordering::SeqCst);
        let handle = self
            .thread
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        if let Some(handle) = handle
            && handle.thread().id() != thread::current().id()
        {
            let _ = handle.join();
        }
    }

    /// Alias for [`Self::shutdown`].
    pub fn stop(&self) {
        self.shutdown();
    }
}

impl Drop for RemoteServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn server_loop(listener: TcpListener, backend: Arc<dyn RemoteBackend>, shutdown: Arc<AtomicBool>) {
    while !shutdown.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _peer)) => handle_connection(stream, backend.as_ref()),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(5));
            }
            Err(_) => {
                thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

fn handle_connection(mut stream: TcpStream, backend: &dyn RemoteBackend) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(CONNECTION_TIMEOUT));
    let _ = stream.set_write_timeout(Some(CONNECTION_TIMEOUT));
    let request = match read_utf(&mut stream) {
        Ok(request) => request,
        Err(_) => return,
    };
    let response = handle_request(backend, &request);
    let _ = write_utf(&mut stream, &response);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::sync::atomic::AtomicUsize;

    // Tests that bind TCP ports run one at a time so a port released by one
    // test cannot be handed to another test while it asserts the port is closed.
    static PORT_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn lock_ports() -> std::sync::MutexGuard<'static, ()> {
        PORT_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    struct MockBackend {
        step_result: Mutex<Result<Option<String>, String>>,
        clock_result: Mutex<Result<Option<String>, String>>,
        run_result: Mutex<Result<Option<String>, String>>,
        measure_result: Mutex<Result<Vec<(String, i64)>, String>>,
        started: Mutex<Vec<String>>,
        debugged: Mutex<Vec<String>>,
        stops: AtomicUsize,
        steps: AtomicUsize,
    }

    impl MockBackend {
        fn new() -> Self {
            MockBackend {
                step_result: Mutex::new(Ok(Some("1a".to_string()))),
                clock_result: Mutex::new(Ok(Some("ff".to_string()))),
                run_result: Mutex::new(Ok(Some("2b".to_string()))),
                measure_result: Mutex::new(Ok(vec![
                    ("clk".to_string(), 1),
                    ("bus".to_string(), -2),
                ])),
                started: Mutex::new(Vec::new()),
                debugged: Mutex::new(Vec::new()),
                stops: AtomicUsize::new(0),
                steps: AtomicUsize::new(0),
            }
        }
    }

    impl RemoteBackend for MockBackend {
        fn step(&self) -> Result<Option<String>, String> {
            self.steps.fetch_add(1, Ordering::SeqCst);
            self.step_result.lock().unwrap().clone()
        }
        fn clock(&self) -> Result<Option<String>, String> {
            self.clock_result.lock().unwrap().clone()
        }
        fn start(&self, file: &str) -> Result<(), String> {
            self.started.lock().unwrap().push(file.to_string());
            Ok(())
        }
        fn debug(&self, file: &str) -> Result<(), String> {
            self.debugged.lock().unwrap().push(file.to_string());
            Ok(())
        }
        fn run(&self) -> Result<Option<String>, String> {
            self.run_result.lock().unwrap().clone()
        }
        fn stop(&self) -> Result<(), String> {
            self.stops.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
        fn measure(&self) -> Result<Vec<(String, i64)>, String> {
            self.measure_result.lock().unwrap().clone()
        }
    }

    fn roundtrip(text: &str) -> String {
        let bytes = encode_modified_utf8(text).unwrap();
        decode_modified_utf8(&bytes).unwrap()
    }

    #[test]
    fn modified_utf8_roundtrip_and_known_encodings() {
        for text in [
            "",
            "step",
            "你好，世界",
            "😀",
            "a\0b",
            "é",
            "\u{0080}\u{07FF}\u{0800}\u{FFFF}",
            "start:C:/tmp/电路😀.dig",
        ] {
            assert_eq!(roundtrip(text), text, "roundtrip failed for {text:?}");
        }
        assert_eq!(encode_modified_utf8("A").unwrap(), vec![0x41]);
        assert_eq!(encode_modified_utf8("\0").unwrap(), vec![0xC0, 0x80]);
        assert_eq!(encode_modified_utf8("é").unwrap(), vec![0xC3, 0xA9]);
        assert_eq!(encode_modified_utf8("中").unwrap(), vec![0xE4, 0xB8, 0xAD]);
        // U+1F600 -> surrogate pair D83D DE00 -> 6 bytes (no 4-byte form).
        assert_eq!(
            encode_modified_utf8("😀").unwrap(),
            vec![0xED, 0xA0, 0xBD, 0xED, 0xB8, 0x80]
        );
        // Java readUTF accepts a raw 0x00 byte as U+0000 as well.
        assert_eq!(decode_modified_utf8(&[0x00]).unwrap(), "\0");
    }

    #[test]
    fn modified_utf8_rejects_malformed_sequences() {
        let bad: &[&[u8]] = &[
            &[0x80],
            &[0xC3],
            &[0xC3, 0x28],
            &[0xE4, 0xB8],
            &[0xE4, 0x28, 0xAD],
            &[0xF0, 0x9F, 0x98, 0x80],
            &[0xED, 0xA0, 0xBD],
            &[0xED, 0xB8, 0x80],
            &[0xFF],
        ];
        for bytes in bad {
            assert!(
                decode_modified_utf8(bytes).is_err(),
                "expected error for {bytes:02x?}"
            );
        }
    }

    #[test]
    fn frame_roundtrip_and_limits() {
        let mut buf = Vec::new();
        write_utf(&mut buf, "measure").unwrap();
        assert_eq!(&buf[..2], &[0x00, 0x07]);
        assert_eq!(&buf[2..], b"measure");
        let mut cursor = Cursor::new(buf);
        assert_eq!(read_utf(&mut cursor).unwrap(), "measure");

        let mut empty = Vec::new();
        write_utf(&mut empty, "").unwrap();
        assert_eq!(empty, vec![0x00, 0x00]);
        assert_eq!(read_utf(&mut Cursor::new(empty)).unwrap(), "");

        let mut chinese = Vec::new();
        write_utf(&mut chinese, "信号").unwrap();
        assert_eq!(u16::from_be_bytes([chinese[0], chinese[1]]) as usize, 6);
        assert_eq!(read_utf(&mut Cursor::new(chinese)).unwrap(), "信号");

        // 65535 bytes is the maximum frame payload.
        let max = "a".repeat(MAX_UTF_BYTES);
        let mut max_frame = Vec::new();
        write_utf(&mut max_frame, &max).unwrap();
        assert_eq!(read_utf(&mut Cursor::new(max_frame)).unwrap(), max);
        let too_long = "a".repeat(MAX_UTF_BYTES + 1);
        assert!(matches!(
            encode_modified_utf8(&too_long),
            Err(RemoteError::FrameTooLong(_))
        ));

        // Truncated frames.
        assert!(matches!(
            read_utf(&mut Cursor::new(vec![0x00])),
            Err(RemoteError::UnexpectedEof)
        ));
        assert!(matches!(
            read_utf(&mut Cursor::new(vec![0x00, 0x05, b'a'])),
            Err(RemoteError::UnexpectedEof)
        ));
    }

    #[test]
    fn parse_commands_matches_java_handler() {
        assert_eq!(parse_command("step"), RemoteCommand::Step);
        assert_eq!(parse_command("STEP"), RemoteCommand::Step);
        assert_eq!(parse_command("step:ignored"), RemoteCommand::Step);
        assert_eq!(parse_command("clock"), RemoteCommand::Clock);
        assert_eq!(parse_command("run"), RemoteCommand::Run);
        assert_eq!(parse_command("stop"), RemoteCommand::Stop);
        assert_eq!(parse_command("measure"), RemoteCommand::Measure);
        assert_eq!(
            parse_command("start:C:\\work\\a.dig"),
            RemoteCommand::Start("C:\\work\\a.dig".to_string())
        );
        assert_eq!(
            parse_command("start:a:b.dig"),
            RemoteCommand::Start("a:b.dig".to_string())
        );
        assert_eq!(
            parse_command("debug:/tmp/x.dig"),
            RemoteCommand::Debug("/tmp/x.dig".to_string())
        );
        assert_eq!(
            parse_command("Start:file.dig"),
            RemoteCommand::Start("file.dig".to_string())
        );
        assert_eq!(
            parse_command("bogus"),
            RemoteCommand::Unknown("bogus".to_string())
        );
        assert_eq!(
            parse_command("BOGUS:arg"),
            RemoteCommand::Unknown("bogus".to_string())
        );
    }

    #[test]
    fn handler_responses_cover_all_commands() {
        let backend = MockBackend::new();
        assert_eq!(handle_request(&backend, "step"), "ok:1a");
        assert_eq!(handle_request(&backend, "clock"), "ok:ff");
        assert_eq!(handle_request(&backend, "run"), "ok:2b");
        assert_eq!(handle_request(&backend, "start:C:/a.dig"), "ok");
        assert_eq!(handle_request(&backend, "debug:C:/b.dig"), "ok");
        assert_eq!(handle_request(&backend, "stop"), "ok");
        assert_eq!(
            handle_request(&backend, "measure"),
            "ok:{\"clk\":1,\"bus\":-2}"
        );
        assert_eq!(handle_request(&backend, "bogus"), "Command bogus unknown!");
        assert_eq!(handle_request(&backend, "start"), "missing file argument");
        assert_eq!(handle_request(&backend, "debug:"), "missing file argument");
        assert_eq!(*backend.started.lock().unwrap(), vec!["C:/a.dig"]);
        assert_eq!(*backend.debugged.lock().unwrap(), vec!["C:/b.dig"]);
        assert_eq!(backend.stops.load(Ordering::SeqCst), 1);
        assert_eq!(backend.steps.load(Ordering::SeqCst), 1);

        // Payload-less step/clock/run -> plain "ok".
        *backend.step_result.lock().unwrap() = Ok(None);
        *backend.clock_result.lock().unwrap() = Ok(None);
        *backend.run_result.lock().unwrap() = Ok(None);
        assert_eq!(handle_request(&backend, "step"), "ok");
        assert_eq!(handle_request(&backend, "clock"), "ok");
        assert_eq!(handle_request(&backend, "run"), "ok");

        // Backend errors are returned verbatim as error text.
        *backend.step_result.lock().unwrap() = Err("error performing a single step".to_string());
        *backend.measure_result.lock().unwrap() = Err("no model available".to_string());
        assert_eq!(
            handle_request(&backend, "step"),
            "error performing a single step"
        );
        assert_eq!(handle_request(&backend, "measure"), "no model available");
    }

    #[test]
    fn measure_json_formatting_and_escaping() {
        assert_eq!(format_measure_json(&[]), "{}");
        assert_eq!(
            format_measure_json(&[("a".to_string(), 0), ("b".to_string(), i64::MIN)]),
            "{\"a\":0,\"b\":-9223372036854775808}"
        );
        assert_eq!(
            format_measure_json(&[("q\"uote\\name\n".to_string(), 7)]),
            "{\"q\\\"uote\\\\name\\n\":7}"
        );
        let parsed: serde_json::Value =
            serde_json::from_str(&format_measure_json(&[("信号".to_string(), 42)])).unwrap();
        assert_eq!(parsed["信号"], 42);
    }

    #[test]
    fn config_defaults_are_disabled_and_loopback_only() {
        let cfg = RemoteConfig::default();
        assert!(!cfg.enabled);
        assert_eq!(cfg.port, DEFAULT_REMOTE_PORT);
        assert!(!cfg.bind_all);
        assert_eq!(cfg.bind_addr(), "127.0.0.1:41114".parse().unwrap());
        let all = RemoteConfig {
            enabled: true,
            port: 1234,
            bind_all: true,
        };
        assert_eq!(all.bind_addr(), "0.0.0.0:1234".parse().unwrap());
        let backend: Arc<dyn RemoteBackend> = Arc::new(MockBackend::new());
        assert!(matches!(
            RemoteServer::start(&cfg, backend),
            Err(RemoteError::Disabled)
        ));
    }

    #[test]
    fn tcp_server_end_to_end() {
        let _ports = lock_ports();
        let backend = Arc::new(MockBackend::new());
        let cfg = RemoteConfig {
            enabled: true,
            port: 0,
            bind_all: false,
        };
        let server = RemoteServer::start(&cfg, backend.clone()).unwrap();
        let addr = server.local_addr();
        assert!(addr.ip().is_loopback());
        assert_ne!(addr.port(), 0);

        let request = |text: &str| -> String {
            let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            write_utf(&mut stream, text).unwrap();
            read_utf(&mut stream).unwrap()
        };

        assert_eq!(request("step"), "ok:1a");
        assert_eq!(request("clock"), "ok:ff");
        assert_eq!(request("run"), "ok:2b");
        assert_eq!(request("start:C:/tmp/😀.dig"), "ok");
        assert_eq!(request("debug:C:/tmp/电路.dig"), "ok");
        assert_eq!(request("measure"), "ok:{\"clk\":1,\"bus\":-2}");
        assert_eq!(request("stop"), "ok");
        assert_eq!(request("nope"), "Command nope unknown!");
        assert_eq!(
            *backend.started.lock().unwrap(),
            vec!["C:/tmp/😀.dig".to_string()]
        );
        assert_eq!(
            *backend.debugged.lock().unwrap(),
            vec!["C:/tmp/电路.dig".to_string()]
        );

        // Chinese signal names survive the modified UTF-8 frame and JSON.
        *backend.measure_result.lock().unwrap() =
            Ok(vec![("信号".to_string(), 5), ("时钟".to_string(), 0)]);
        let measured = request("measure");
        assert!(measured.starts_with("ok:"), "{measured}");
        let json: serde_json::Value = serde_json::from_str(&measured[3..]).unwrap();
        assert_eq!(json["信号"], 5);
        assert_eq!(json["时钟"], 0);

        server.shutdown();
        assert!(
            TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_err(),
            "server should stop accepting after shutdown"
        );
    }

    #[test]
    fn server_reports_port_in_use() {
        let _ports = lock_ports();
        let blocker = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = blocker.local_addr().unwrap().port();
        let cfg = RemoteConfig {
            enabled: true,
            port,
            bind_all: false,
        };
        let backend: Arc<dyn RemoteBackend> = Arc::new(MockBackend::new());
        match RemoteServer::start(&cfg, backend) {
            Err(RemoteError::PortInUse(p)) => assert_eq!(p, port),
            other => panic!("expected PortInUse, got {other:?}"),
        }
        drop(blocker);
    }

    #[test]
    fn malformed_and_truncated_frames_do_not_kill_the_server() {
        let _ports = lock_ports();
        let backend = Arc::new(MockBackend::new());
        let cfg = RemoteConfig {
            enabled: true,
            port: 0,
            bind_all: false,
        };
        let server = RemoteServer::start(&cfg, backend).unwrap();
        let addr = server.local_addr();

        // Invalid modified UTF-8 payload -> connection closed without response.
        {
            let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            stream.write_all(&[0x00, 0x02, 0xFF, 0xFF]).unwrap();
            let mut buf = [0u8; 8];
            let n = stream.read(&mut buf).unwrap_or(0);
            assert_eq!(n, 0, "malformed frame must close the connection");
        }
        // Truncated frame (length says 10, only 2 bytes sent, then EOF).
        {
            let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).unwrap();
            stream.write_all(&[0x00, 0x0A, b'a', b'b']).unwrap();
            drop(stream);
        }
        // Client that connects and sends nothing: server times out (5 s) and
        // continues; we do not wait for it here, just verify a valid request
        // still works afterwards.
        {
            let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            write_utf(&mut stream, "measure").unwrap();
            assert_eq!(read_utf(&mut stream).unwrap(), "ok:{\"clk\":1,\"bus\":-2}");
        }
        server.shutdown();
    }

    #[test]
    fn server_handles_sequential_clients() {
        let _ports = lock_ports();
        let backend = Arc::new(MockBackend::new());
        let cfg = RemoteConfig {
            enabled: true,
            port: 0,
            bind_all: false,
        };
        let server = RemoteServer::start(&cfg, backend.clone()).unwrap();
        let addr = server.local_addr();
        for i in 0..8 {
            let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            write_utf(&mut stream, &format!("start:file{i}.dig")).unwrap();
            assert_eq!(read_utf(&mut stream).unwrap(), "ok");
        }
        assert_eq!(backend.started.lock().unwrap().len(), 8);
        server.shutdown();
    }

    #[test]
    fn shutdown_is_idempotent_and_thread_safe() {
        let _ports = lock_ports();
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<RemoteServer>();

        let backend = Arc::new(MockBackend::new());
        let cfg = RemoteConfig {
            enabled: true,
            port: 0,
            bind_all: false,
        };
        let server = Arc::new(RemoteServer::start(&cfg, backend).unwrap());
        let addr = server.local_addr();

        let stopper = Arc::clone(&server);
        let handle = thread::spawn(move || stopper.shutdown());
        handle.join().unwrap();
        // Second call (and the stop alias) are no-ops after shutdown.
        server.shutdown();
        server.stop();
        assert!(TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_err());
    }

    #[test]
    fn stop_alias_stops_accepting() {
        let _ports = lock_ports();
        let backend = Arc::new(MockBackend::new());
        let cfg = RemoteConfig {
            enabled: true,
            port: 0,
            bind_all: false,
        };
        let server = RemoteServer::start(&cfg, backend).unwrap();
        let addr = server.local_addr();
        {
            let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            write_utf(&mut stream, "step").unwrap();
            assert_eq!(read_utf(&mut stream).unwrap(), "ok:1a");
        }
        server.stop();
        assert!(TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_err());
    }
}
