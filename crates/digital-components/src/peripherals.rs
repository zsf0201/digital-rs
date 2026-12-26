//! Peripheral components: terminal, keyboard, VGA, graphic RAM, LED matrix,
//! telnet, MIDI, rotary encoder and stepper motors.
//!
//! The module is intentionally split into pure state machines (which can be
//! tested without a simulation model) and thin [`Node`] adapters that plug
//! them into [`digital_core::model::Model`].  Behaviour follows the Java
//! reference implementation in `gui/components/terminal`,
//! `gui/components/graphics`, `core/io` and `core/io/telnet`.

use digital_core::attrs::Attrs;
use digital_core::bits::{bits_up, mask};
use digital_core::model::{
    CoreError, CoreResult, Model, Node, Signal, SignalId, WriteCtx, wrong_bits_message,
};
use digital_formats::DigElement;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn check_bits(sig: &Signal, expected: u32) -> CoreResult<()> {
    if sig.bits != expected {
        return Err(wrong_bits_message(sig.bits, expected));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Terminal
// ---------------------------------------------------------------------------

/// Maximum number of UTF-16 code units stored by [`ConsoleTerminal`]
/// (Java `ConsoleTerminal.MAX_TERMINAL_STORED`).
pub const MAX_TERMINAL_STORED: usize = 2048;

/// Port of `CharDeleter`: deletes the last UTF-16 code unit and keeps track of
/// the cursor column, including the line-feed special case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharDeleter {
    text: Vec<u16>,
    pos: i32,
}

impl CharDeleter {
    pub fn new(text: &str, pos: i32) -> Self {
        Self {
            text: text.encode_utf16().collect(),
            pos,
        }
    }

    pub fn from_utf16(text: Vec<u16>, pos: i32) -> Self {
        Self { text, pos }
    }

    /// Deletes the last code unit and returns `self` for chained calls.
    pub fn delete(mut self) -> Self {
        self.delete_in_place();
        self
    }

    pub fn delete_in_place(&mut self) {
        let len = self.text.len();
        if len > 0 {
            let last = self.text[len - 1];
            self.text.pop();
            self.pos -= 1;
            if last == u16::from(b'\n') {
                self.pos = 0;
                let mut p = len as i32 - 2;
                while p >= 0 && self.text[p as usize] != u16::from(b'\n') {
                    self.pos += 1;
                    p -= 1;
                }
            }
        }
    }

    pub fn text(&self) -> String {
        String::from_utf16_lossy(&self.text)
    }

    pub fn utf16(&self) -> &[u16] {
        &self.text
    }

    pub fn pos(&self) -> i32 {
        self.pos
    }
}

/// Simple terminal that stores at most [`MAX_TERMINAL_STORED`] code units
/// (Java `ConsoleTerminal`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConsoleTerminal {
    text: Vec<u16>,
}

impl ConsoleTerminal {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_char(&mut self, value: u16) {
        if self.text.len() < MAX_TERMINAL_STORED {
            self.text.push(value);
        }
    }

    pub fn text(&self) -> String {
        String::from_utf16_lossy(&self.text)
    }

    pub fn utf16(&self) -> &[u16] {
        &self.text
    }

    pub fn len(&self) -> usize {
        self.text.len()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
}

/// Screen model of `TerminalDialog`: newline (`\n`/`\r`), backspace (`\x08`),
/// form feed / clear (`\x0c`) and automatic line wrap at `width` columns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalScreen {
    width: usize,
    height: usize,
    text: Vec<u16>,
    pos: i32,
}

impl TerminalScreen {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width: width.max(1),
            height,
            text: Vec::new(),
            pos: 0,
        }
    }

    pub fn add_char(&mut self, value: u16) {
        match value {
            13 | 10 => {
                self.pos = 0;
                self.text.push(u16::from(b'\n'));
            }
            8 => {
                let cd = CharDeleter::from_utf16(std::mem::take(&mut self.text), self.pos).delete();
                self.text = cd.utf16().to_vec();
                self.pos = cd.pos();
            }
            12 => {
                self.pos = 0;
                self.text.clear();
            }
            _ => {
                self.text.push(value);
                self.pos += 1;
                if self.pos as usize == self.width {
                    self.pos = 0;
                    self.text.push(u16::from(b'\n'));
                }
            }
        }
    }

    pub fn text(&self) -> String {
        String::from_utf16_lossy(&self.text)
    }

    pub fn utf16(&self) -> &[u16] {
        &self.text
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn pos(&self) -> i32 {
        self.pos
    }

    pub fn clear(&mut self) {
        self.pos = 0;
        self.text.clear();
    }

    /// Zero-based line index of the cursor (number of line feeds emitted).
    pub fn cursor_line(&self) -> usize {
        self.text.iter().filter(|&&c| c == u16::from(b'\n')).count()
    }

    /// Zero-based column of the cursor.
    pub fn cursor_col(&self) -> usize {
        self.pos.max(0) as usize
    }
}

/// Output sink of a [`TerminalNode`].
#[derive(Clone, Debug)]
pub enum TerminalOutput {
    Screen(TerminalScreen),
    Console(ConsoleTerminal),
}

impl TerminalOutput {
    pub fn add_char(&mut self, value: u16) {
        match self {
            TerminalOutput::Screen(s) => s.add_char(value),
            TerminalOutput::Console(c) => c.add_char(value),
        }
    }

    pub fn text(&self) -> String {
        match self {
            TerminalOutput::Screen(s) => s.text(),
            TerminalOutput::Console(c) => c.text(),
        }
    }

    pub fn clear(&mut self) {
        match self {
            TerminalOutput::Screen(s) => s.clear(),
            TerminalOutput::Console(c) => c.text.clear(),
        }
    }

    /// Snapshot of the visible terminal state.
    pub fn snapshot(&self) -> TerminalSnapshot {
        match self {
            TerminalOutput::Screen(s) => TerminalSnapshot {
                text: s.text(),
                width: s.width(),
                height: s.height(),
                cursor_line: s.cursor_line(),
                cursor_col: s.cursor_col(),
                pos: s.pos(),
                screen: true,
            },
            TerminalOutput::Console(c) => TerminalSnapshot {
                text: c.text(),
                width: 0,
                height: 0,
                cursor_line: 0,
                cursor_col: 0,
                pos: 0,
                screen: false,
            },
        }
    }
}

/// Shared handle to a terminal's output, used by the GUI and tests.
#[derive(Clone, Debug)]
pub struct TerminalHandle(Arc<Mutex<TerminalOutput>>);

impl TerminalHandle {
    pub fn new(output: TerminalOutput) -> Self {
        Self(Arc::new(Mutex::new(output)))
    }

    pub fn add_char(&self, value: u16) {
        lock(&self.0).add_char(value);
    }

    /// Appends every UTF-16 code unit of `text` to the terminal output.
    pub fn input_str(&self, text: &str) {
        let mut out = lock(&self.0);
        for unit in text.encode_utf16() {
            out.add_char(unit);
        }
    }

    pub fn text(&self) -> String {
        lock(&self.0).text()
    }

    pub fn clear(&self) {
        lock(&self.0).clear();
    }

    /// Snapshot of the visible terminal state.
    pub fn snapshot(&self) -> TerminalSnapshot {
        lock(&self.0).snapshot()
    }

    pub fn screen(&self) -> Option<TerminalScreen> {
        match &*lock(&self.0) {
            TerminalOutput::Screen(s) => Some(s.clone()),
            TerminalOutput::Console(_) => None,
        }
    }

    pub fn console(&self) -> Option<ConsoleTerminal> {
        match &*lock(&self.0) {
            TerminalOutput::Console(c) => Some(c.clone()),
            TerminalOutput::Screen(_) => None,
        }
    }
}

/// Java `Terminal`: on a rising clock edge with `en` high, a non-zero data
/// value is appended to the terminal output.
pub struct TerminalNode {
    data: SignalId,
    clk: SignalId,
    en: SignalId,
    last_clock: bool,
    output: TerminalHandle,
}

impl TerminalNode {
    pub fn new(
        data: SignalId,
        clk: SignalId,
        en: SignalId,
        output: TerminalOutput,
    ) -> (Self, TerminalHandle) {
        let handle = TerminalHandle::new(output);
        (
            Self {
                data,
                clk,
                en,
                last_clock: false,
                output: handle.clone(),
            },
            handle,
        )
    }

    pub fn screen(
        data: SignalId,
        clk: SignalId,
        en: SignalId,
        width: usize,
        height: usize,
    ) -> (Self, TerminalHandle) {
        Self::new(
            data,
            clk,
            en,
            TerminalOutput::Screen(TerminalScreen::new(width, height)),
        )
    }

    pub fn console(data: SignalId, clk: SignalId, en: SignalId) -> (Self, TerminalHandle) {
        Self::new(
            data,
            clk,
            en,
            TerminalOutput::Console(ConsoleTerminal::new()),
        )
    }

    pub fn handle(&self) -> TerminalHandle {
        self.output.clone()
    }
}

impl Node for TerminalNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        check_bits(&signals[self.clk], 1)?;
        check_bits(&signals[self.en], 1)?;
        let clock = signals[self.clk].get_bool();
        if !self.last_clock && clock && signals[self.en].get_bool() {
            let value = signals[self.data].get_value();
            if value != 0 {
                self.output.add_char((value & 0xFFFF) as u16);
            }
        }
        self.last_clock = clock;
        Ok(())
    }

    fn write(&mut self, _signals: &mut [Signal], _ctx: &mut WriteCtx) -> CoreResult<()> {
        Ok(())
    }

    fn has_state(&self) -> bool {
        true
    }
}

// ---------------------------------------------------------------------------
// Keyboard
// ---------------------------------------------------------------------------

/// FIFO of UTF-16 code units typed on the virtual keyboard.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyboardQueue {
    chars: VecDeque<u16>,
}

impl KeyboardQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, value: u16) {
        self.chars.push_back(value);
    }

    pub fn push_str(&mut self, text: &str) {
        self.chars.extend(text.encode_utf16());
    }

    /// Returns the oldest code unit or `0` if the queue is empty.
    pub fn get_char(&self) -> u16 {
        self.chars.front().copied().unwrap_or(0)
    }

    pub fn delete_first_char(&mut self) {
        self.chars.pop_front();
    }

    pub fn clear(&mut self) {
        self.chars.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    pub fn len(&self) -> usize {
        self.chars.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = u16> + '_ {
        self.chars.iter().copied()
    }
}

/// Outputs of the keyboard node: `data` is `None` when the output is high-Z.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyboardOutputs {
    pub data: Option<u16>,
    pub available: bool,
}

/// Pure state machine of Java `Keyboard`.
#[derive(Clone, Debug)]
pub struct Keyboard {
    queue: KeyboardQueue,
    last_clock: bool,
    enable: bool,
}

impl Default for Keyboard {
    fn default() -> Self {
        Self::new()
    }
}

impl Keyboard {
    pub fn new() -> Self {
        Self {
            queue: KeyboardQueue::new(),
            last_clock: false,
            enable: false,
        }
    }

    pub fn queue(&self) -> &KeyboardQueue {
        &self.queue
    }

    pub fn queue_mut(&mut self) -> &mut KeyboardQueue {
        &mut self.queue
    }

    /// Samples `C`, `en` and the optional `clr` extension.  A rising clock
    /// edge with `en` high removes the oldest character; `clr` clears the
    /// whole queue.
    pub fn read_inputs(&mut self, clock: bool, enable: bool, clear: bool) {
        self.enable = enable;
        if clear {
            self.queue.clear();
        }
        if clock && !self.last_clock && enable {
            self.queue.delete_first_char();
        }
        self.last_clock = clock;
    }

    pub fn outputs(&self) -> KeyboardOutputs {
        let c = self.queue.get_char();
        KeyboardOutputs {
            data: if self.enable { Some(c) } else { None },
            available: c != 0,
        }
    }

    /// Snapshot of the queued UTF-16 code units and current outputs.
    pub fn snapshot(&self) -> KeyboardSnapshot {
        let out = self.outputs();
        let queue: Vec<u16> = self.queue.iter().collect();
        KeyboardSnapshot {
            text: String::from_utf16_lossy(&queue),
            queue,
            data: out.data,
            available: out.available,
        }
    }
}

/// Shared handle to a keyboard queue.
#[derive(Clone, Debug)]
pub struct KeyboardHandle(Arc<Mutex<Keyboard>>);

impl KeyboardHandle {
    pub fn new() -> Self {
        Self(Arc::new(Mutex::new(Keyboard::new())))
    }

    pub fn push(&self, value: u16) {
        lock(&self.0).queue_mut().push(value);
    }

    pub fn push_str(&self, text: &str) {
        lock(&self.0).queue_mut().push_str(text);
    }

    pub fn clear(&self) {
        lock(&self.0).queue_mut().clear();
    }

    pub fn get_char(&self) -> u16 {
        lock(&self.0).queue().get_char()
    }

    pub fn len(&self) -> usize {
        lock(&self.0).queue().len()
    }

    pub fn is_empty(&self) -> bool {
        lock(&self.0).queue().is_empty()
    }

    pub fn snapshot(&self) -> Vec<u16> {
        lock(&self.0).queue().iter().collect()
    }

    /// Full snapshot of the queue and current outputs.
    pub fn state(&self) -> KeyboardSnapshot {
        lock(&self.0).snapshot()
    }
}

impl Default for KeyboardHandle {
    fn default() -> Self {
        Self::new()
    }
}

/// One key of the on-screen keyboard matrix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyboardKey {
    pub label: &'static str,
    pub code: u16,
    pub wide: bool,
}

impl KeyboardKey {
    const fn new(label: &'static str, code: u16) -> Self {
        Self {
            label,
            code,
            wide: false,
        }
    }

    const fn wide(label: &'static str, code: u16) -> Self {
        Self {
            label,
            code,
            wide: true,
        }
    }
}

/// Rows of the virtual keyboard.  Arrow keys use the control codes
/// `17..=20` like Java `KeyboardDialog`; Enter is `13` and Backspace `8`.
pub fn keyboard_matrix() -> &'static [&'static [KeyboardKey]] {
    static ROWS: &[&[KeyboardKey]] = &[
        &[
            KeyboardKey::new("1", b'1' as u16),
            KeyboardKey::new("2", b'2' as u16),
            KeyboardKey::new("3", b'3' as u16),
            KeyboardKey::new("4", b'4' as u16),
            KeyboardKey::new("5", b'5' as u16),
            KeyboardKey::new("6", b'6' as u16),
            KeyboardKey::new("7", b'7' as u16),
            KeyboardKey::new("8", b'8' as u16),
            KeyboardKey::new("9", b'9' as u16),
            KeyboardKey::new("0", b'0' as u16),
            KeyboardKey::wide("Bksp", 8),
        ],
        &[
            KeyboardKey::new("Q", b'Q' as u16),
            KeyboardKey::new("W", b'W' as u16),
            KeyboardKey::new("E", b'E' as u16),
            KeyboardKey::new("R", b'R' as u16),
            KeyboardKey::new("T", b'T' as u16),
            KeyboardKey::new("Y", b'Y' as u16),
            KeyboardKey::new("U", b'U' as u16),
            KeyboardKey::new("I", b'I' as u16),
            KeyboardKey::new("O", b'O' as u16),
            KeyboardKey::new("P", b'P' as u16),
        ],
        &[
            KeyboardKey::new("A", b'A' as u16),
            KeyboardKey::new("S", b'S' as u16),
            KeyboardKey::new("D", b'D' as u16),
            KeyboardKey::new("F", b'F' as u16),
            KeyboardKey::new("G", b'G' as u16),
            KeyboardKey::new("H", b'H' as u16),
            KeyboardKey::new("J", b'J' as u16),
            KeyboardKey::new("K", b'K' as u16),
            KeyboardKey::new("L", b'L' as u16),
            KeyboardKey::wide("Enter", 13),
        ],
        &[
            KeyboardKey::new("Z", b'Z' as u16),
            KeyboardKey::new("X", b'X' as u16),
            KeyboardKey::new("C", b'C' as u16),
            KeyboardKey::new("V", b'V' as u16),
            KeyboardKey::new("B", b'B' as u16),
            KeyboardKey::new("N", b'N' as u16),
            KeyboardKey::new("M", b'M' as u16),
            KeyboardKey::new(",", b',' as u16),
            KeyboardKey::new(".", b'.' as u16),
            KeyboardKey::new("/", b'/' as u16),
        ],
        &[
            KeyboardKey::new("\u{2190}", 19),
            KeyboardKey::new("\u{2191}", 17),
            KeyboardKey::new("\u{2193}", 18),
            KeyboardKey::new("\u{2192}", 20),
            KeyboardKey::wide("Space", 32),
            KeyboardKey::new("Tab", 9),
            KeyboardKey::new("Esc", 27),
        ],
    ];
    ROWS
}

/// Java `Keyboard`: inputs `C`, `en` (and optional host `clr`), outputs
/// `D` (16 bit UTF-16 code unit, high-Z when disabled) and `av`.
pub struct KeyboardNode {
    clk: SignalId,
    en: SignalId,
    clr: Option<SignalId>,
    data: SignalId,
    avail: SignalId,
    keyboard: KeyboardHandle,
}

impl KeyboardNode {
    pub fn new(
        clk: SignalId,
        en: SignalId,
        clr: Option<SignalId>,
        data: SignalId,
        avail: SignalId,
    ) -> (Self, KeyboardHandle) {
        let handle = KeyboardHandle::new();
        (
            Self::with_handle(clk, en, clr, data, avail, handle.clone()),
            handle,
        )
    }

    pub fn with_handle(
        clk: SignalId,
        en: SignalId,
        clr: Option<SignalId>,
        data: SignalId,
        avail: SignalId,
        keyboard: KeyboardHandle,
    ) -> Self {
        Self {
            clk,
            en,
            clr,
            data,
            avail,
            keyboard,
        }
    }

    pub fn handle(&self) -> KeyboardHandle {
        self.keyboard.clone()
    }
}

impl Node for KeyboardNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        check_bits(&signals[self.clk], 1)?;
        check_bits(&signals[self.en], 1)?;
        let clear = match self.clr {
            Some(id) => {
                check_bits(&signals[id], 1)?;
                signals[id].get_bool()
            }
            None => false,
        };
        let clock = signals[self.clk].get_bool();
        let enable = signals[self.en].get_bool();
        lock(&self.keyboard.0).read_inputs(clock, enable, clear);
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        let out = lock(&self.keyboard.0).outputs();
        match out.data {
            Some(value) => ctx.set(signals, self.data, u64::from(value))?,
            None => ctx.set_high_z(signals, self.data)?,
        }
        ctx.set_bool(signals, self.avail, out.available)?;
        Ok(())
    }

    fn has_state(&self) -> bool {
        true
    }
}

// ---------------------------------------------------------------------------
// VGA
// ---------------------------------------------------------------------------

/// 24-bit RGB colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const BLACK: Rgb = Rgb { r: 0, g: 0, b: 0 };
    pub const WHITE: Rgb = Rgb {
        r: 255,
        g: 255,
        b: 255,
    };
    pub const RED: Rgb = Rgb { r: 255, g: 0, b: 0 };
    pub const GREEN: Rgb = Rgb { r: 0, g: 255, b: 0 };
    pub const BLUE: Rgb = Rgb { r: 0, g: 0, b: 255 };
    pub const YELLOW: Rgb = Rgb {
        r: 255,
        g: 255,
        b: 0,
    };
    pub const CYAN: Rgb = Rgb {
        r: 0,
        g: 255,
        b: 255,
    };
    pub const MAGENTA: Rgb = Rgb {
        r: 255,
        g: 0,
        b: 255,
    };
    pub const ORANGE: Rgb = Rgb {
        r: 255,
        g: 200,
        b: 0,
    };
    pub const PINK: Rgb = Rgb {
        r: 255,
        g: 175,
        b: 175,
    };

    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub const fn gray(v: u8) -> Self {
        Self { r: v, g: v, b: v }
    }

    pub const fn to_rgb24(self) -> u32 {
        ((self.r as u32) << 16) | ((self.g as u32) << 8) | self.b as u32
    }

    pub const fn from_rgb24(v: u32) -> Self {
        Self {
            r: ((v >> 16) & 0xFF) as u8,
            g: ((v >> 8) & 0xFF) as u8,
            b: (v & 0xFF) as u8,
        }
    }

    pub const fn to_rgba32(self) -> u32 {
        0xFF00_0000 | self.to_rgb24()
    }
}

/// RGB frame buffer (row-major, `0x00RRGGBB` pixels).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameBuffer {
    width: usize,
    height: usize,
    pixels: Vec<u32>,
}

impl FrameBuffer {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; width.saturating_mul(height)],
        }
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn pixels(&self) -> &[u32] {
        &self.pixels
    }

    pub fn get(&self, x: usize, y: usize) -> Option<u32> {
        if x < self.width && y < self.height {
            Some(self.pixels[y * self.width + x])
        } else {
            None
        }
    }

    pub fn set(&mut self, x: usize, y: usize, rgb: Rgb) {
        if x < self.width && y < self.height {
            self.pixels[y * self.width + x] = rgb.to_rgb24();
        }
    }

    pub fn set_rgb24(&mut self, x: usize, y: usize, rgb24: u32) {
        if x < self.width && y < self.height {
            self.pixels[y * self.width + x] = rgb24 & 0x00FF_FFFF;
        }
    }

    /// Converts the frame to tightly packed RGBA8 bytes.
    pub fn to_rgba8(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixels.len() * 4);
        for &p in &self.pixels {
            out.extend_from_slice(&[
                ((p >> 16) & 0xFF) as u8,
                ((p >> 8) & 0xFF) as u8,
                (p & 0xFF) as u8,
                0xFF,
            ]);
        }
        out
    }
}

/// Port of `VGA.SyncDetector`.
#[derive(Clone, Debug, Default)]
pub struct SyncDetector {
    last_s: bool,
    high: i32,
    high_len: i32,
    low: i32,
    low_len: i32,
}

impl SyncDetector {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, s: bool) -> bool {
        if s {
            self.high += 1;
            if !self.last_s {
                self.low_len = self.low;
                self.low = 0;
            }
        } else {
            self.low += 1;
            if self.last_s {
                self.high_len = self.high;
                self.high = 0;
            }
        }

        let mut result = false;
        if self.low_len > 0 && self.high_len > 0 {
            if self.low_len > self.high_len {
                result = self.last_s && !s;
            } else {
                result = !self.last_s && s;
            }
        }
        self.last_s = s;
        result
    }

    pub fn is_neg_polarity(&self) -> bool {
        self.low_len < self.high_len
    }

    pub fn sync_pulse(&self) -> i32 {
        if self.is_neg_polarity() {
            self.low_len
        } else {
            self.high_len
        }
    }

    pub fn high_len(&self) -> i32 {
        self.high_len
    }

    pub fn low_len(&self) -> i32 {
        self.low_len
    }
}

/// One VGA timing mode (Java `VGA.VideoMode`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VideoMode {
    pub refresh: i32,
    pub pix_clock: f64,
    pub h_display: i32,
    pub h_front_porch: i32,
    pub h_sync: i32,
    pub h_back_porch: i32,
    pub v_display: i32,
    pub v_front_porch: i32,
    pub v_sync: i32,
    pub v_back_porch: i32,
    pub h_negative: bool,
    pub v_negative: bool,
}

impl VideoMode {
    pub fn id(&self) -> VideoId {
        VideoId {
            width: self.h_display + self.h_front_porch + self.h_sync + self.h_back_porch,
            h_sync: self.h_sync,
            h_negative: self.h_negative,
            height: self.v_display + self.v_front_porch + self.v_sync + self.v_back_porch,
            v_sync: self.v_sync,
            v_negative: self.v_negative,
        }
    }

    pub fn create_image(&self) -> FrameBuffer {
        FrameBuffer::new(
            self.h_display.max(0) as usize,
            self.v_display.max(0) as usize,
        )
    }

    pub fn set_pixel(&self, image: &mut FrameBuffer, x_pos: i32, y_pos: i32, color: Rgb) {
        let x = x_pos - self.h_back_porch;
        let y = y_pos - self.v_back_porch;
        if x >= 0 && x < self.h_display && y >= 0 && y < self.v_display {
            image.set(x as usize, y as usize, color);
        }
    }

    pub fn name(&self) -> String {
        format!(
            "{}x{}x{}Hz, {}MHz",
            self.h_display, self.v_display, self.refresh, self.pix_clock
        )
    }
}

impl fmt::Display for VideoMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name())
    }
}

/// Key used to identify a VGA mode from measured sync timings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VideoId {
    pub width: i32,
    pub h_sync: i32,
    pub h_negative: bool,
    pub height: i32,
    pub v_sync: i32,
    pub v_negative: bool,
}

impl fmt::Display for VideoId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "line len={}, hSync len={}, hNegative={}, line count={}, vSync len={}, vNegative={}",
            self.width, self.h_sync, self.h_negative, self.height, self.v_sync, self.v_negative
        )
    }
}

/// All video modes known to the Java implementation (in declaration order).
pub static VGA_MODES: &[VideoMode] = &[
    VideoMode {
        refresh: 70,
        pix_clock: 25.175,
        h_display: 640,
        h_front_porch: 16,
        h_sync: 96,
        h_back_porch: 48,
        v_display: 350,
        v_front_porch: 37,
        v_sync: 2,
        v_back_porch: 60,
        h_negative: false,
        v_negative: true,
    },
    VideoMode {
        refresh: 85,
        pix_clock: 31.5,
        h_display: 640,
        h_front_porch: 32,
        h_sync: 64,
        h_back_porch: 96,
        v_display: 350,
        v_front_porch: 32,
        v_sync: 3,
        v_back_porch: 60,
        h_negative: false,
        v_negative: true,
    },
    VideoMode {
        refresh: 70,
        pix_clock: 25.175,
        h_display: 640,
        h_front_porch: 16,
        h_sync: 96,
        h_back_porch: 48,
        v_display: 400,
        v_front_porch: 12,
        v_sync: 2,
        v_back_porch: 35,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 85,
        pix_clock: 31.5,
        h_display: 640,
        h_front_porch: 32,
        h_sync: 64,
        h_back_porch: 96,
        v_display: 400,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 41,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 60,
        pix_clock: 25.175,
        h_display: 640,
        h_front_porch: 16,
        h_sync: 96,
        h_back_porch: 48,
        v_display: 480,
        v_front_porch: 10,
        v_sync: 2,
        v_back_porch: 33,
        h_negative: true,
        v_negative: true,
    },
    VideoMode {
        refresh: 60,
        pix_clock: 25.0,
        h_display: 640,
        h_front_porch: 16,
        h_sync: 96,
        h_back_porch: 48,
        v_display: 480,
        v_front_porch: 10,
        v_sync: 8,
        v_back_porch: 23,
        h_negative: true,
        v_negative: true,
    },
    VideoMode {
        refresh: 73,
        pix_clock: 31.5,
        h_display: 640,
        h_front_porch: 24,
        h_sync: 40,
        h_back_porch: 128,
        v_display: 480,
        v_front_porch: 9,
        v_sync: 2,
        v_back_porch: 29,
        h_negative: true,
        v_negative: true,
    },
    VideoMode {
        refresh: 75,
        pix_clock: 31.5,
        h_display: 640,
        h_front_porch: 16,
        h_sync: 64,
        h_back_porch: 120,
        v_display: 480,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 16,
        h_negative: true,
        v_negative: true,
    },
    VideoMode {
        refresh: 85,
        pix_clock: 36.0,
        h_display: 640,
        h_front_porch: 56,
        h_sync: 56,
        h_back_porch: 80,
        v_display: 480,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 25,
        h_negative: true,
        v_negative: true,
    },
    VideoMode {
        refresh: 100,
        pix_clock: 43.16,
        h_display: 640,
        h_front_porch: 40,
        h_sync: 64,
        h_back_porch: 104,
        v_display: 480,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 25,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 85,
        pix_clock: 35.5,
        h_display: 720,
        h_front_porch: 36,
        h_sync: 72,
        h_back_porch: 108,
        v_display: 400,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 42,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 60,
        pix_clock: 27.0,
        h_display: 720,
        h_front_porch: 16,
        h_sync: 62,
        h_back_porch: 60,
        v_display: 480,
        v_front_porch: 9,
        v_sync: 6,
        v_back_porch: 30,
        h_negative: true,
        v_negative: true,
    },
    VideoMode {
        refresh: 60,
        pix_clock: 34.96,
        h_display: 768,
        h_front_porch: 24,
        h_sync: 80,
        h_back_porch: 104,
        v_display: 576,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 17,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 72,
        pix_clock: 42.93,
        h_display: 768,
        h_front_porch: 32,
        h_sync: 80,
        h_back_porch: 112,
        v_display: 576,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 21,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 75,
        pix_clock: 45.51,
        h_display: 768,
        h_front_porch: 40,
        h_sync: 80,
        h_back_porch: 120,
        v_display: 576,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 22,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 85,
        pix_clock: 51.84,
        h_display: 768,
        h_front_porch: 40,
        h_sync: 80,
        h_back_porch: 120,
        v_display: 576,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 25,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 100,
        pix_clock: 62.57,
        h_display: 768,
        h_front_porch: 48,
        h_sync: 80,
        h_back_porch: 128,
        v_display: 576,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 31,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 56,
        pix_clock: 36.0,
        h_display: 800,
        h_front_porch: 24,
        h_sync: 72,
        h_back_porch: 128,
        v_display: 600,
        v_front_porch: 1,
        v_sync: 2,
        v_back_porch: 22,
        h_negative: false,
        v_negative: false,
    },
    VideoMode {
        refresh: 60,
        pix_clock: 40.0,
        h_display: 800,
        h_front_porch: 40,
        h_sync: 128,
        h_back_porch: 88,
        v_display: 600,
        v_front_porch: 1,
        v_sync: 4,
        v_back_porch: 23,
        h_negative: false,
        v_negative: false,
    },
    VideoMode {
        refresh: 75,
        pix_clock: 49.5,
        h_display: 800,
        h_front_porch: 16,
        h_sync: 80,
        h_back_porch: 160,
        v_display: 600,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 21,
        h_negative: false,
        v_negative: false,
    },
    VideoMode {
        refresh: 72,
        pix_clock: 50.0,
        h_display: 800,
        h_front_porch: 56,
        h_sync: 120,
        h_back_porch: 64,
        v_display: 600,
        v_front_porch: 37,
        v_sync: 6,
        v_back_porch: 23,
        h_negative: false,
        v_negative: false,
    },
    VideoMode {
        refresh: 85,
        pix_clock: 56.25,
        h_display: 800,
        h_front_porch: 32,
        h_sync: 64,
        h_back_porch: 152,
        v_display: 600,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 27,
        h_negative: false,
        v_negative: false,
    },
    VideoMode {
        refresh: 100,
        pix_clock: 68.18,
        h_display: 800,
        h_front_porch: 48,
        h_sync: 88,
        h_back_porch: 136,
        v_display: 600,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 32,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 43,
        pix_clock: 44.9,
        h_display: 1024,
        h_front_porch: 8,
        h_sync: 176,
        h_back_porch: 56,
        v_display: 768,
        v_front_porch: 0,
        v_sync: 8,
        v_back_porch: 41,
        h_negative: false,
        v_negative: false,
    },
    VideoMode {
        refresh: 60,
        pix_clock: 65.0,
        h_display: 1024,
        h_front_porch: 24,
        h_sync: 136,
        h_back_porch: 160,
        v_display: 768,
        v_front_porch: 3,
        v_sync: 6,
        v_back_porch: 29,
        h_negative: true,
        v_negative: true,
    },
    VideoMode {
        refresh: 70,
        pix_clock: 75.0,
        h_display: 1024,
        h_front_porch: 24,
        h_sync: 136,
        h_back_porch: 144,
        v_display: 768,
        v_front_porch: 3,
        v_sync: 6,
        v_back_porch: 29,
        h_negative: true,
        v_negative: true,
    },
    VideoMode {
        refresh: 75,
        pix_clock: 78.8,
        h_display: 1024,
        h_front_porch: 16,
        h_sync: 96,
        h_back_porch: 176,
        v_display: 768,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 28,
        h_negative: false,
        v_negative: false,
    },
    VideoMode {
        refresh: 85,
        pix_clock: 94.5,
        h_display: 1024,
        h_front_porch: 48,
        h_sync: 96,
        h_back_porch: 208,
        v_display: 768,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 36,
        h_negative: false,
        v_negative: false,
    },
    VideoMode {
        refresh: 100,
        pix_clock: 113.31,
        h_display: 1024,
        h_front_porch: 72,
        h_sync: 112,
        h_back_porch: 184,
        v_display: 768,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 42,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 75,
        pix_clock: 108.0,
        h_display: 1152,
        h_front_porch: 64,
        h_sync: 128,
        h_back_porch: 256,
        v_display: 864,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 32,
        h_negative: false,
        v_negative: false,
    },
    VideoMode {
        refresh: 85,
        pix_clock: 119.65,
        h_display: 1152,
        h_front_porch: 72,
        h_sync: 128,
        h_back_porch: 200,
        v_display: 864,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 39,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 100,
        pix_clock: 143.47,
        h_display: 1152,
        h_front_porch: 80,
        h_sync: 128,
        h_back_porch: 208,
        v_display: 864,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 47,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 60,
        pix_clock: 81.62,
        h_display: 1152,
        h_front_porch: 64,
        h_sync: 120,
        h_back_porch: 184,
        v_display: 864,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 27,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 60,
        pix_clock: 72.25,
        h_display: 1280,
        h_front_porch: 110,
        h_sync: 40,
        h_back_porch: 220,
        v_display: 720,
        v_front_porch: 5,
        v_sync: 5,
        v_back_porch: 20,
        h_negative: false,
        v_negative: false,
    },
    VideoMode {
        refresh: 60,
        pix_clock: 108.0,
        h_display: 1280,
        h_front_porch: 48,
        h_sync: 112,
        h_back_porch: 248,
        v_display: 1024,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 38,
        h_negative: false,
        v_negative: false,
    },
    VideoMode {
        refresh: 75,
        pix_clock: 135.0,
        h_display: 1280,
        h_front_porch: 16,
        h_sync: 144,
        h_back_porch: 248,
        v_display: 1024,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 38,
        h_negative: false,
        v_negative: false,
    },
    VideoMode {
        refresh: 85,
        pix_clock: 157.5,
        h_display: 1280,
        h_front_porch: 64,
        h_sync: 160,
        h_back_porch: 224,
        v_display: 1024,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 44,
        h_negative: false,
        v_negative: false,
    },
    VideoMode {
        refresh: 100,
        pix_clock: 190.96,
        h_display: 1280,
        h_front_porch: 96,
        h_sync: 144,
        h_back_porch: 240,
        v_display: 1024,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 57,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 60,
        pix_clock: 83.46,
        h_display: 1280,
        h_front_porch: 64,
        h_sync: 136,
        h_back_porch: 200,
        v_display: 800,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 24,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 60,
        pix_clock: 102.1,
        h_display: 1280,
        h_front_porch: 80,
        h_sync: 136,
        h_back_porch: 216,
        v_display: 960,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 30,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 72,
        pix_clock: 124.54,
        h_display: 1280,
        h_front_porch: 88,
        h_sync: 136,
        h_back_porch: 224,
        v_display: 960,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 37,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 75,
        pix_clock: 129.86,
        h_display: 1280,
        h_front_porch: 88,
        h_sync: 136,
        h_back_porch: 224,
        v_display: 960,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 38,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 85,
        pix_clock: 148.5,
        h_display: 1280,
        h_front_porch: 64,
        h_sync: 160,
        h_back_porch: 224,
        v_display: 960,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 47,
        h_negative: false,
        v_negative: false,
    },
    VideoMode {
        refresh: 100,
        pix_clock: 178.99,
        h_display: 1280,
        h_front_porch: 96,
        h_sync: 144,
        h_back_porch: 240,
        v_display: 960,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 53,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 60,
        pix_clock: 85.86,
        h_display: 1368,
        h_front_porch: 72,
        h_sync: 144,
        h_back_porch: 216,
        v_display: 768,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 23,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 60,
        pix_clock: 122.61,
        h_display: 1400,
        h_front_porch: 88,
        h_sync: 152,
        h_back_porch: 240,
        v_display: 1050,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 33,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 72,
        pix_clock: 149.34,
        h_display: 1400,
        h_front_porch: 96,
        h_sync: 152,
        h_back_porch: 248,
        v_display: 1050,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 40,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 75,
        pix_clock: 155.85,
        h_display: 1400,
        h_front_porch: 96,
        h_sync: 152,
        h_back_porch: 248,
        v_display: 1050,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 42,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 85,
        pix_clock: 179.26,
        h_display: 1400,
        h_front_porch: 104,
        h_sync: 152,
        h_back_porch: 256,
        v_display: 1050,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 49,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 100,
        pix_clock: 214.39,
        h_display: 1400,
        h_front_porch: 112,
        h_sync: 152,
        h_back_porch: 264,
        v_display: 1050,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 58,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 60,
        pix_clock: 106.47,
        h_display: 1440,
        h_front_porch: 80,
        h_sync: 152,
        h_back_porch: 232,
        v_display: 900,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 28,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 60,
        pix_clock: 162.0,
        h_display: 1600,
        h_front_porch: 64,
        h_sync: 192,
        h_back_porch: 304,
        v_display: 1200,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 46,
        h_negative: false,
        v_negative: false,
    },
    VideoMode {
        refresh: 100,
        pix_clock: 280.64,
        h_display: 1600,
        h_front_porch: 128,
        h_sync: 176,
        h_back_porch: 304,
        v_display: 1200,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 67,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 60,
        pix_clock: 147.14,
        h_display: 1680,
        h_front_porch: 104,
        h_sync: 184,
        h_back_porch: 288,
        v_display: 1050,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 33,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 60,
        pix_clock: 204.8,
        h_display: 1792,
        h_front_porch: 128,
        h_sync: 200,
        h_back_porch: 328,
        v_display: 1344,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 46,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 75,
        pix_clock: 261.0,
        h_display: 1792,
        h_front_porch: 96,
        h_sync: 216,
        h_back_porch: 352,
        v_display: 1344,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 69,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 60,
        pix_clock: 218.3,
        h_display: 1856,
        h_front_porch: 96,
        h_sync: 224,
        h_back_porch: 352,
        v_display: 1392,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 43,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 75,
        pix_clock: 288.0,
        h_display: 1856,
        h_front_porch: 128,
        h_sync: 224,
        h_back_porch: 352,
        v_display: 1392,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 104,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 60,
        pix_clock: 148.5,
        h_display: 1920,
        h_front_porch: 88,
        h_sync: 44,
        h_back_porch: 148,
        v_display: 1080,
        v_front_porch: 4,
        v_sync: 4,
        v_back_porch: 37,
        h_negative: true,
        v_negative: true,
    },
    VideoMode {
        refresh: 60,
        pix_clock: 193.16,
        h_display: 1920,
        h_front_porch: 128,
        h_sync: 208,
        h_back_porch: 336,
        v_display: 1200,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 38,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 60,
        pix_clock: 234.0,
        h_display: 1920,
        h_front_porch: 128,
        h_sync: 208,
        h_back_porch: 344,
        v_display: 1440,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 56,
        h_negative: true,
        v_negative: false,
    },
    VideoMode {
        refresh: 75,
        pix_clock: 297.0,
        h_display: 1920,
        h_front_porch: 144,
        h_sync: 224,
        h_back_porch: 352,
        v_display: 1440,
        v_front_porch: 1,
        v_sync: 3,
        v_back_porch: 56,
        h_negative: true,
        v_negative: false,
    },
];

/// Looks up a video mode by its measured sync timings.
pub fn find_video_mode(id: VideoId) -> Option<&'static VideoMode> {
    VGA_MODES.iter().find(|m| m.id() == id)
}

/// Pure state machine of Java `VGA`.
#[derive(Clone, Debug)]
pub struct Vga {
    r_bits: u32,
    max_col: u64,
    x_pos: i32,
    y_pos: i32,
    line_count: i32,
    line_len: i32,
    line_len_stable: i32,
    line_count_stable: i32,
    image: Option<FrameBuffer>,
    mode: Option<&'static VideoMode>,
    h_sync_detection: SyncDetector,
    v_sync_detection: SyncDetector,
    last_clock: bool,
    pixel_writes: u64,
}

impl Vga {
    pub fn new(r_bits: u32) -> Self {
        Self {
            r_bits,
            max_col: bits_up(1, r_bits).wrapping_sub(1),
            x_pos: 0,
            y_pos: 0,
            line_count: 0,
            line_len: 0,
            line_len_stable: 0,
            line_count_stable: 0,
            image: None,
            mode: None,
            h_sync_detection: SyncDetector::new(),
            v_sync_detection: SyncDetector::new(),
            last_clock: false,
            pixel_writes: 0,
        }
    }

    pub fn r_bits(&self) -> u32 {
        self.r_bits
    }

    pub fn max_col(&self) -> u64 {
        self.max_col
    }

    pub fn x_pos(&self) -> i32 {
        self.x_pos
    }

    pub fn y_pos(&self) -> i32 {
        self.y_pos
    }

    pub fn line_len(&self) -> i32 {
        self.line_len
    }

    pub fn line_count(&self) -> i32 {
        self.line_count
    }

    pub fn mode(&self) -> Option<&'static VideoMode> {
        self.mode
    }

    pub fn mode_name(&self) -> Option<String> {
        self.mode.map(|m| m.name())
    }

    pub fn frame_buffer(&self) -> Option<&FrameBuffer> {
        self.image.as_ref()
    }

    pub fn frame_buffer_mut(&mut self) -> Option<&mut FrameBuffer> {
        self.image.as_mut()
    }

    /// Number of pixels written so far (monotonic; used by the GUI to skip
    /// re-converting an unchanged frame buffer).
    pub fn pixel_writes(&self) -> u64 {
        self.pixel_writes
    }

    /// Snapshot of the decoded frame buffer and timing state.
    pub fn snapshot(&self) -> VgaSnapshot {
        let (width, height, rgba) = match (&self.mode, &self.image) {
            (Some(mode), Some(image)) => (
                mode.h_display.max(0) as usize,
                mode.v_display.max(0) as usize,
                image.to_rgba8(),
            ),
            _ => (0, 0, Vec::new()),
        };
        VgaSnapshot {
            mode: self.mode_name(),
            width,
            height,
            x_pos: self.x_pos,
            y_pos: self.y_pos,
            line_len: self.line_len,
            line_count: self.line_count,
            r_bits: self.r_bits,
            pixel_writes: self.pixel_writes,
            rgba: Arc::new(rgba),
        }
    }

    fn col(&self, value: u64) -> u8 {
        value
            .saturating_mul(255)
            .checked_div(self.max_col)
            .unwrap_or(0)
            .min(255) as u8
    }

    fn set_line_count(&mut self, lc: i32) {
        if lc == self.line_count {
            self.line_count_stable += 1;
        } else {
            self.line_count_stable = 0;
        }
        self.line_count = lc;
    }

    fn set_line_len(&mut self, ll: i32) {
        if ll == self.line_len {
            self.line_len_stable += 1;
        } else {
            self.line_len_stable = 0;
        }
        self.line_len = ll;
    }

    fn set_pixel(&mut self, x_pos: i32, y_pos: i32, color: Rgb) -> CoreResult<()> {
        if self.mode.is_none() {
            let id = VideoId {
                width: self.line_len,
                h_sync: self.h_sync_detection.sync_pulse(),
                h_negative: self.h_sync_detection.is_neg_polarity(),
                height: self.line_count,
                v_sync: if self.line_len == 0 {
                    0
                } else {
                    (self.v_sync_detection.sync_pulse() + self.line_len / 2) / self.line_len
                },
                v_negative: self.v_sync_detection.is_neg_polarity(),
            };
            let mode = find_video_mode(id)
                .ok_or_else(|| CoreError::new(format!("VGA mode not detected: {id}")))?;
            self.mode = Some(mode);
            self.image = Some(mode.create_image());
        }
        if let (Some(mode), Some(image)) = (self.mode, self.image.as_mut()) {
            mode.set_pixel(image, x_pos, y_pos, color);
            self.pixel_writes = self.pixel_writes.wrapping_add(1);
        }
        Ok(())
    }

    /// Samples one pixel clock tick.  `r`, `g` and `b` are raw colour values
    /// (same bit width); `h`/`v` are the sync inputs.
    pub fn read_inputs(
        &mut self,
        r: u64,
        g: u64,
        b: u64,
        h: bool,
        v: bool,
        clock: bool,
    ) -> CoreResult<()> {
        if clock && !self.last_clock {
            self.x_pos += 1;
            if self.h_sync_detection.add(h) {
                self.set_line_len(self.x_pos);
                self.x_pos = 0;
                self.y_pos += 1;
            }
            if self.v_sync_detection.add(v) {
                self.set_line_count(self.y_pos);
                self.y_pos = 0;
            }
            if self.line_count_stable > 2 && self.line_len_stable > 100 {
                let color = Rgb::new(self.col(r), self.col(g), self.col(b));
                self.set_pixel(self.x_pos, self.y_pos, color)?;
            }
        }
        self.last_clock = clock;
        Ok(())
    }
}

/// Java `VGA` node adapter.
pub struct VgaNode {
    r: SignalId,
    g: SignalId,
    b: SignalId,
    h: SignalId,
    v: SignalId,
    clk: SignalId,
    vga: Arc<Mutex<Vga>>,
}

impl VgaNode {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        r: SignalId,
        g: SignalId,
        b: SignalId,
        h: SignalId,
        v: SignalId,
        clk: SignalId,
        r_bits: u32,
    ) -> (Self, Arc<Mutex<Vga>>) {
        let vga = Arc::new(Mutex::new(Vga::new(r_bits)));
        (
            Self {
                r,
                g,
                b,
                h,
                v,
                clk,
                vga: vga.clone(),
            },
            vga,
        )
    }

    pub fn handle(&self) -> Arc<Mutex<Vga>> {
        self.vga.clone()
    }
}

impl Node for VgaNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let bits = signals[self.r].bits;
        check_bits(&signals[self.g], bits)?;
        check_bits(&signals[self.b], bits)?;
        check_bits(&signals[self.h], 1)?;
        check_bits(&signals[self.v], 1)?;
        check_bits(&signals[self.clk], 1)?;
        let mut vga = lock(&self.vga);
        vga.read_inputs(
            signals[self.r].get_value(),
            signals[self.g].get_value(),
            signals[self.b].get_value(),
            signals[self.h].get_bool(),
            signals[self.v].get_bool(),
            signals[self.clk].get_bool(),
        )
    }

    fn write(&mut self, _signals: &mut [Signal], _ctx: &mut WriteCtx) -> CoreResult<()> {
        Ok(())
    }

    fn has_state(&self) -> bool {
        true
    }
}

// ---------------------------------------------------------------------------
// GraphicCard
// ---------------------------------------------------------------------------

/// Colour depth modes supported by the graphic RAM palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorDepth {
    /// 1 bit: index 0 white, 1 black.
    Mono1,
    /// 4 bit: 16 palette entries.
    Palette4,
    /// 8 bit: 256 palette entries.
    Palette8,
    /// 15 bit high colour: 5 bits per channel (0RRRRRGGGGGBBBBB).
    HighColor15,
    /// 16 bit: palette below 0x8000, 5-5-5 high colour from 0x8000.
    Rgb16,
    /// Any other bit width: palette lookup, high colour from 0x8000.
    Palette(u32),
}

impl ColorDepth {
    pub fn from_bits(bits: u32) -> Self {
        match bits {
            1 => ColorDepth::Mono1,
            4 => ColorDepth::Palette4,
            8 => ColorDepth::Palette8,
            15 => ColorDepth::HighColor15,
            16 => ColorDepth::Rgb16,
            other => ColorDepth::Palette(other),
        }
    }

    pub fn bits(self) -> u32 {
        match self {
            ColorDepth::Mono1 => 1,
            ColorDepth::Palette4 => 4,
            ColorDepth::Palette8 => 8,
            ColorDepth::HighColor15 => 15,
            ColorDepth::Rgb16 => 16,
            ColorDepth::Palette(bits) => bits,
        }
    }
}

fn comp(c: u32, values: u32) -> u8 {
    (255 * c / (values - 1)) as u8
}

fn high_color(value: u32) -> Rgb {
    let v = value & 0x7FFF;
    Rgb::new(
        comp((v >> 10) & 31, 32),
        comp((v >> 5) & 31, 32),
        comp(v & 31, 32),
    )
}

/// Port of `GraphicComponent.createPalette` for palette indices below 0x8000.
pub fn palette_color(index: u64) -> Rgb {
    match index {
        0 => Rgb::WHITE,
        1 => Rgb::BLACK,
        2 => Rgb::RED,
        3 => Rgb::GREEN,
        4 => Rgb::BLUE,
        5 => Rgb::YELLOW,
        6 => Rgb::CYAN,
        7 => Rgb::MAGENTA,
        8 => Rgb::ORANGE,
        9 => Rgb::PINK,
        32..=63 => {
            let g = (index - 32) as u32;
            let v = 255 - comp(g, 32) as u32;
            Rgb::gray(v as u8)
        }
        64..=127 => {
            let i = (index - 64) as u32;
            Rgb::new(comp((i >> 4) & 3, 4), comp((i >> 2) & 3, 4), comp(i & 3, 4))
        }
        0x8000..=0xFFFF => high_color((index & 0xFFFF) as u32),
        _ => Rgb::BLACK,
    }
}

/// Decodes one pixel value using an explicit colour depth.
pub fn decode_pixel_with_depth(value: u64, depth: ColorDepth) -> Rgb {
    match depth {
        ColorDepth::Mono1 => {
            if value & 1 == 0 {
                Rgb::WHITE
            } else {
                Rgb::BLACK
            }
        }
        ColorDepth::Palette4 => palette_color(value & 0xF),
        ColorDepth::Palette8 => palette_color(value & 0xFF),
        ColorDepth::HighColor15 => high_color((value & 0x7FFF) as u32),
        ColorDepth::Rgb16 => {
            let v = (value & 0xFFFF) as u32;
            if v >= 0x8000 {
                high_color(v)
            } else {
                palette_color(u64::from(v))
            }
        }
        ColorDepth::Palette(bits) => {
            let v = value & mask(bits);
            if bits >= 16 && v >= 0x8000 {
                high_color((v & 0xFFFF) as u32)
            } else {
                palette_color(v)
            }
        }
    }
}

/// Decodes one pixel value for a graphic RAM configured with `bits` data bits.
pub fn decode_pixel(value: u64, bits: u32) -> Rgb {
    decode_pixel_with_depth(value, ColorDepth::from_bits(bits))
}

fn data_field_set(memory: &mut Vec<u64>, addr: usize, value: u64) {
    if addr >= memory.len() {
        let new_len = addr.saturating_mul(2).max(32);
        memory.resize(new_len, 0);
    }
    memory[addr] = value;
}

/// Pure model of Java `GraphicCard`: a RAM with two banks and a colour
/// palette decoder.
#[derive(Clone, Debug)]
pub struct GraphicCard {
    width: usize,
    height: usize,
    bank_size: usize,
    bits: u32,
    memory: Vec<u64>,
    addr: usize,
    last_clk: bool,
    ld: bool,
    last_bank: bool,
    last_graphic_bank: Option<bool>,
    graphic_update_count: u64,
}

impl GraphicCard {
    pub fn new(width: usize, height: usize, bits: u32) -> Self {
        let width = width.max(1);
        let height = height.max(1);
        let bank_size = width.saturating_mul(height);
        let size = bank_size.saturating_mul(2);
        Self {
            width,
            height,
            bank_size,
            bits,
            memory: vec![0; size],
            addr: 0,
            last_clk: false,
            ld: false,
            last_bank: false,
            last_graphic_bank: None,
            graphic_update_count: 0,
        }
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn bits(&self) -> u32 {
        self.bits
    }

    pub fn size(&self) -> usize {
        self.bank_size * 2
    }

    pub fn addr_bits(&self) -> u32 {
        let size = self.size() as u64;
        let mut a = 1u32;
        while a < 64 && (1u64 << a) < size {
            a += 1;
        }
        a
    }

    pub fn memory(&self) -> &[u64] {
        &self.memory
    }

    pub fn memory_mut(&mut self) -> &mut Vec<u64> {
        &mut self.memory
    }

    pub fn addr(&self) -> usize {
        self.addr
    }

    pub fn ld(&self) -> bool {
        self.ld
    }

    pub fn last_graphic_bank(&self) -> Option<bool> {
        self.last_graphic_bank
    }

    pub fn graphic_update_count(&self) -> u64 {
        self.graphic_update_count
    }

    pub fn set_word(&mut self, addr: usize, value: u64) {
        data_field_set(&mut self.memory, addr, value);
    }

    pub fn word(&self, addr: usize) -> u64 {
        self.memory.get(addr).copied().unwrap_or(0)
    }

    fn mark_graphic(&mut self, bank: bool) {
        self.last_graphic_bank = Some(bank);
        self.graphic_update_count += 1;
    }

    /// Samples the RAM inputs (`A`, `str`, `C`, `ld`, `B`, `D`).
    pub fn read_inputs(
        &mut self,
        addr: u64,
        str_in: bool,
        clk: bool,
        ld_in: bool,
        bank_in: bool,
        data_in: u64,
    ) {
        let mut data = 0u64;
        let str_ = if !self.last_clk && clk {
            if str_in {
                data = data_in;
            }
            str_in
        } else {
            false
        };

        self.ld = ld_in;
        if self.ld || str_ {
            self.addr = addr as usize;
        }

        let bank = bank_in;
        if str_ {
            data_field_set(&mut self.memory, self.addr, data);
            if (self.addr >= self.bank_size) == bank {
                self.mark_graphic(bank);
            }
        }
        if self.last_bank != bank {
            self.mark_graphic(bank);
        }
        self.last_bank = bank;
        self.last_clk = clk;
    }

    /// Output `D`: `Some(word)` when `ld` is high, `None` for high-Z.
    pub fn output(&self) -> Option<u64> {
        if self.ld {
            Some(self.memory.get(self.addr).copied().unwrap_or(0))
        } else {
            None
        }
    }

    pub fn pixel(&self, x: usize, y: usize, bank: bool) -> Rgb {
        if x >= self.width || y >= self.height {
            return Rgb::BLACK;
        }
        let offset = if bank { self.bank_size } else { 0 } + y * self.width + x;
        let word = self.memory.get(offset).copied().unwrap_or(0);
        decode_pixel(word, self.bits)
    }

    pub fn frame(&self, bank: bool) -> Vec<Rgb> {
        let mut out = Vec::with_capacity(self.bank_size);
        for y in 0..self.height {
            for x in 0..self.width {
                out.push(self.pixel(x, y, bank));
            }
        }
        out
    }

    pub fn frame_rgb24(&self, bank: bool) -> Vec<u32> {
        self.frame(bank).into_iter().map(Rgb::to_rgb24).collect()
    }

    /// Snapshot of the bank that was written last (Java `lastGraphicBank`).
    pub fn snapshot(&self) -> GraphicCardSnapshot {
        let bank = self.last_graphic_bank.unwrap_or(false);
        self.snapshot_for_bank(bank)
    }

    /// Snapshot of an explicit bank (`false` = bank 0, `true` = bank 1).
    pub fn snapshot_for_bank(&self, bank: bool) -> GraphicCardSnapshot {
        let frame = self.frame(bank);
        let mut rgba = Vec::with_capacity(frame.len() * 4);
        for c in &frame {
            rgba.extend_from_slice(&[c.r, c.g, c.b, 0xFF]);
        }
        GraphicCardSnapshot {
            width: self.width,
            height: self.height,
            bits: self.bits,
            bank,
            addr: self.addr,
            ld: self.ld,
            update_count: self.graphic_update_count,
            memory_len: self.memory.len(),
            rgba: Arc::new(rgba),
        }
    }
}

/// Java `GraphicCard` node adapter.
pub struct GraphicCardNode {
    addr: SignalId,
    str_in: SignalId,
    clk: SignalId,
    ld_in: SignalId,
    bank_in: SignalId,
    data_in: SignalId,
    out: SignalId,
    card: Arc<Mutex<GraphicCard>>,
    label: String,
}

impl GraphicCardNode {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        addr: SignalId,
        str_in: SignalId,
        clk: SignalId,
        ld_in: SignalId,
        bank_in: SignalId,
        data_in: SignalId,
        out: SignalId,
        width: usize,
        height: usize,
        bits: u32,
    ) -> (Self, Arc<Mutex<GraphicCard>>) {
        let card = Arc::new(Mutex::new(GraphicCard::new(width, height, bits)));
        (
            Self {
                addr,
                str_in,
                clk,
                ld_in,
                bank_in,
                data_in,
                out,
                card: card.clone(),
                label: String::new(),
            },
            card,
        )
    }

    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    pub fn handle(&self) -> Arc<Mutex<GraphicCard>> {
        self.card.clone()
    }
}

impl Node for GraphicCardNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let bits = signals[self.data_in].bits;
        let mut card = lock(&self.card);
        if bits != card.bits() {
            return Err(wrong_bits_message(bits, card.bits()));
        }
        check_bits(&signals[self.addr], card.addr_bits())?;
        check_bits(&signals[self.str_in], 1)?;
        check_bits(&signals[self.clk], 1)?;
        check_bits(&signals[self.ld_in], 1)?;
        check_bits(&signals[self.bank_in], 1)?;
        card.read_inputs(
            signals[self.addr].get_value(),
            signals[self.str_in].get_bool(),
            signals[self.clk].get_bool(),
            signals[self.ld_in].get_bool(),
            signals[self.bank_in].get_bool(),
            signals[self.data_in].get_value(),
        );
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        let out = lock(&self.card).output();
        match out {
            Some(value) => ctx.set(signals, self.out, value)?,
            None => ctx.set_high_z(signals, self.out)?,
        }
        Ok(())
    }

    fn has_state(&self) -> bool {
        true
    }

    fn set_program_memory(&mut self, data: &[u64]) {
        *lock(&self.card).memory_mut() = data.to_vec();
    }

    fn ram_label(&self) -> Option<&str> {
        Some(&self.label)
    }

    fn set_ram_word(&mut self, addr: usize, value: u64) {
        lock(&self.card).set_word(addr, value);
    }
}

// ---------------------------------------------------------------------------
// LED matrix
// ---------------------------------------------------------------------------

/// Pure model of Java `LedMatrix`: a multiplexed matrix of LEDs.
#[derive(Clone, Debug)]
pub struct LedMatrix {
    row_data_bits: u32,
    col_addr_bits: u32,
    width: usize,
    height: usize,
    data: Vec<u64>,
    color: Rgb,
    persist: bool,
    last_col: Option<usize>,
}

impl LedMatrix {
    pub fn new(row_data_bits: u32, col_addr_bits: u32, color: Rgb, persist: bool) -> Self {
        let row_data_bits = row_data_bits.clamp(1, 64);
        // Java allocates `1 << colAddrBits` longs; clamp to keep a hostile
        // attribute from exhausting memory.
        let col_addr_bits = col_addr_bits.min(16);
        let width = 1usize << col_addr_bits;
        let height = row_data_bits as usize;
        Self {
            row_data_bits,
            col_addr_bits,
            width,
            height,
            data: vec![0; width],
            color,
            persist,
            last_col: None,
        }
    }

    pub fn row_data_bits(&self) -> u32 {
        self.row_data_bits
    }

    pub fn col_addr_bits(&self) -> u32 {
        self.col_addr_bits
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn color(&self) -> Rgb {
        self.color
    }

    pub fn persist(&self) -> bool {
        self.persist
    }

    pub fn data(&self) -> &[u64] {
        &self.data
    }

    pub fn last_col(&self) -> Option<usize> {
        self.last_col
    }

    /// Samples `r-data` and `c-addr`; returns true if the stored data changed.
    pub fn update(&mut self, row_data: u64, col_addr: u64) -> bool {
        let col = col_addr as usize;
        if col < self.width && (!self.persist || self.data[col] != row_data) {
            self.data[col] = row_data;
            self.last_col = Some(col);
            true
        } else {
            false
        }
    }

    pub fn is_lit(&self, x: usize, y: usize) -> bool {
        if x >= self.width || y >= self.height {
            return false;
        }
        let on = (self.data[x] >> y) & 1 != 0;
        on && (self.persist || self.last_col == Some(x))
    }

    pub fn pixel(&self, x: usize, y: usize) -> Rgb {
        if self.is_lit(x, y) {
            self.color
        } else {
            Rgb::BLACK
        }
    }

    /// Row-major frame (`y * width + x`).
    pub fn frame(&self) -> Vec<Rgb> {
        let mut out = Vec::with_capacity(self.width * self.height);
        for y in 0..self.height {
            for x in 0..self.width {
                out.push(self.pixel(x, y));
            }
        }
        out
    }

    /// Snapshot of the matrix data and lit pixels.
    pub fn snapshot(&self) -> LedMatrixSnapshot {
        let mut lit = Vec::with_capacity(self.width * self.height);
        for y in 0..self.height {
            for x in 0..self.width {
                lit.push(self.is_lit(x, y));
            }
        }
        LedMatrixSnapshot {
            width: self.width,
            height: self.height,
            row_data_bits: self.row_data_bits,
            col_addr_bits: self.col_addr_bits,
            color: self.color,
            persist: self.persist,
            last_col: self.last_col,
            data: self.data.clone(),
            lit,
        }
    }
}

/// Java `LedMatrix` node adapter.
pub struct LedMatrixNode {
    row_data: SignalId,
    col_addr: SignalId,
    matrix: Arc<Mutex<LedMatrix>>,
}

impl LedMatrixNode {
    pub fn new(
        row_data: SignalId,
        col_addr: SignalId,
        row_data_bits: u32,
        col_addr_bits: u32,
        color: Rgb,
        persist: bool,
    ) -> (Self, Arc<Mutex<LedMatrix>>) {
        let matrix = Arc::new(Mutex::new(LedMatrix::new(
            row_data_bits,
            col_addr_bits,
            color,
            persist,
        )));
        (
            Self {
                row_data,
                col_addr,
                matrix: matrix.clone(),
            },
            matrix,
        )
    }

    pub fn handle(&self) -> Arc<Mutex<LedMatrix>> {
        self.matrix.clone()
    }
}

impl Node for LedMatrixNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let mut matrix = lock(&self.matrix);
        check_bits(&signals[self.row_data], matrix.row_data_bits())?;
        check_bits(&signals[self.col_addr], matrix.col_addr_bits())?;
        matrix.update(
            signals[self.row_data].get_value(),
            signals[self.col_addr].get_value(),
        );
        Ok(())
    }

    fn write(&mut self, _signals: &mut [Signal], _ctx: &mut WriteCtx) -> CoreResult<()> {
        Ok(())
    }

    fn has_state(&self) -> bool {
        true
    }
}

// ---------------------------------------------------------------------------
// Telnet
// ---------------------------------------------------------------------------

/// Size of the telnet receive buffer (Java `new ByteBuffer(1024)`).
pub const TELNET_BUFFER_SIZE: usize = 1024;
/// Default telnet port (`Keys.PORT`).
pub const TELNET_DEFAULT_PORT: u16 = 23;
/// Maximum number of entries kept in the GUI traffic log.
pub const TELNET_LOG_LIMIT: usize = 256;
/// Maximum bytes coalesced into one traffic log entry.
pub const TELNET_LOG_CHUNK: usize = 64;

/// Direction of one telnet traffic log entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TelnetDirection {
    Sent,
    Received,
}

/// One (coalesced) chunk of bytes sent to or received from a telnet client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TelnetLogEntry {
    pub direction: TelnetDirection,
    pub bytes: Vec<u8>,
}

/// Ring buffer ported from `core/io/telnet/ByteBuffer.java`.
#[derive(Clone, Debug)]
pub struct ByteRingBuffer {
    data: Vec<u8>,
    size: usize,
    newest: usize,
    oldest: usize,
    in_buffer: usize,
}

impl ByteRingBuffer {
    pub fn new(size: usize) -> Self {
        let size = size.max(1);
        Self {
            data: vec![0; size],
            size,
            newest: 0,
            oldest: 0,
            in_buffer: 0,
        }
    }

    pub fn put(&mut self, value: u8) {
        if self.in_buffer < self.size {
            self.data[self.newest] = value;
            self.newest = (self.newest + 1) % self.size;
            self.in_buffer += 1;
        }
    }

    pub fn peek(&self) -> Option<u8> {
        if self.in_buffer > 0 {
            Some(self.data[self.oldest])
        } else {
            None
        }
    }

    pub fn delete(&mut self) {
        if self.in_buffer > 0 {
            self.oldest = (self.oldest + 1) % self.size;
            self.in_buffer -= 1;
        }
    }

    pub fn delete_all(&mut self) {
        self.oldest = 0;
        self.newest = 0;
        self.in_buffer = 0;
    }

    pub fn has_data(&self) -> bool {
        self.in_buffer > 0
    }

    pub fn len(&self) -> usize {
        self.in_buffer
    }

    pub fn is_empty(&self) -> bool {
        self.in_buffer == 0
    }

    pub fn capacity(&self) -> usize {
        self.size
    }
}

/// Errors returned while binding or running a telnet server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TelnetError {
    PortInUse(u16),
    BindFailed { port: u16, message: String },
    Io(String),
}

impl fmt::Display for TelnetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TelnetError::PortInUse(port) => {
                write!(f, "port {port} is already in use")
            }
            TelnetError::BindFailed { port, message } => {
                write!(f, "could not bind telnet server on port {port}: {message}")
            }
            TelnetError::Io(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for TelnetError {}

/// TCP server behind the `Telnet` component.
///
/// The server keeps running while the simulation is stopped (like Java
/// `ServerHolder`), accepts one client at a time and buffers up to
/// [`TELNET_BUFFER_SIZE`] received bytes.  A missing client never affects the
/// simulation: `send` is a no-op and the receive buffer simply stays empty.
pub struct TelnetServer {
    port: u16,
    buffer: Arc<Mutex<ByteRingBuffer>>,
    client: Arc<Mutex<Option<TcpStream>>>,
    log: Arc<Mutex<VecDeque<TelnetLogEntry>>>,
    shutdown: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    telnet_escape: AtomicBool,
    accept_thread: Mutex<Option<JoinHandle<()>>>,
}

impl TelnetServer {
    /// Binds a server on the loopback interface (`127.0.0.1`).  Port `0`
    /// selects an ephemeral port; use [`TelnetServer::port`] to read it.
    pub fn bind(port: u16) -> Result<Arc<Self>, TelnetError> {
        Self::bind_on(IpAddr::V4(Ipv4Addr::LOCALHOST), port)
    }

    pub fn bind_on(addr: IpAddr, port: u16) -> Result<Arc<Self>, TelnetError> {
        let listener = TcpListener::bind(SocketAddr::new(addr, port)).map_err(|e| {
            if e.kind() == ErrorKind::AddrInUse {
                TelnetError::PortInUse(port)
            } else {
                TelnetError::BindFailed {
                    port,
                    message: e.to_string(),
                }
            }
        })?;
        let actual_port = listener.local_addr().map(|a| a.port()).unwrap_or(port);
        listener
            .set_nonblocking(true)
            .map_err(|e| TelnetError::BindFailed {
                port: actual_port,
                message: e.to_string(),
            })?;

        let server = Arc::new(Self {
            port: actual_port,
            buffer: Arc::new(Mutex::new(ByteRingBuffer::new(TELNET_BUFFER_SIZE))),
            client: Arc::new(Mutex::new(None)),
            log: Arc::new(Mutex::new(VecDeque::new())),
            shutdown: Arc::new(AtomicBool::new(false)),
            alive: Arc::new(AtomicBool::new(true)),
            telnet_escape: AtomicBool::new(false),
            accept_thread: Mutex::new(None),
        });
        let accept_server = server.clone();
        let handle = thread::spawn(move || accept_server.accept_loop(listener));
        *lock(&server.accept_thread) = Some(handle);
        Ok(server)
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst) && !self.shutdown.load(Ordering::SeqCst)
    }

    pub fn set_telnet_escape(&self, enabled: bool) {
        self.telnet_escape.store(enabled, Ordering::SeqCst);
    }

    pub fn telnet_escape(&self) -> bool {
        self.telnet_escape.load(Ordering::SeqCst)
    }

    pub fn send(&self, value: u8) {
        let mut guard = lock(&self.client);
        if let Some(stream) = guard.as_mut()
            && stream
                .write_all(&[value])
                .and_then(|_| stream.flush())
                .is_err()
        {
            *guard = None;
        }
        drop(guard);
        self.push_log(TelnetDirection::Sent, value);
    }

    /// Sends a byte slice to the connected client (no-op without a client)
    /// and records it in the traffic log.
    pub fn send_bytes(&self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let mut guard = lock(&self.client);
        if let Some(stream) = guard.as_mut()
            && stream
                .write_all(bytes)
                .and_then(|_| stream.flush())
                .is_err()
        {
            *guard = None;
        }
        drop(guard);
        for &byte in bytes {
            self.push_log(TelnetDirection::Sent, byte);
        }
    }

    /// Sends UTF-8 text to the connected client.
    pub fn send_text(&self, text: &str) {
        self.send_bytes(text.as_bytes());
    }

    /// True while a telnet client is connected.
    pub fn is_connected(&self) -> bool {
        lock(&self.client).is_some()
    }

    /// Copy of the bounded traffic log (oldest first).
    pub fn log(&self) -> Vec<TelnetLogEntry> {
        lock(&self.log).iter().cloned().collect()
    }

    pub fn clear_log(&self) {
        lock(&self.log).clear();
    }

    /// Snapshot of the server state and traffic log.
    pub fn snapshot(&self) -> TelnetSnapshot {
        TelnetSnapshot {
            port: self.port,
            alive: self.is_alive(),
            telnet_escape: self.telnet_escape(),
            buffered_len: self.buffered_len(),
            connected: self.is_connected(),
            log: self.log(),
        }
    }

    pub fn peek(&self) -> Option<u8> {
        lock(&self.buffer).peek()
    }

    pub fn delete_oldest(&self) {
        lock(&self.buffer).delete();
    }

    pub fn delete_all(&self) {
        lock(&self.buffer).delete_all();
    }

    pub fn has_data(&self) -> bool {
        lock(&self.buffer).has_data()
    }

    pub fn buffered_len(&self) -> usize {
        lock(&self.buffer).len()
    }

    pub fn shutdown(&self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Some(stream) = lock(&self.client).take() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    }

    fn push_byte(&self, value: u8) {
        lock(&self.buffer).put(value);
        self.push_log(TelnetDirection::Received, value);
    }

    fn push_log(&self, direction: TelnetDirection, byte: u8) {
        let mut log = lock(&self.log);
        if let Some(last) = log.back_mut()
            && last.direction == direction
            && last.bytes.len() < TELNET_LOG_CHUNK
        {
            last.bytes.push(byte);
            return;
        }
        if log.len() >= TELNET_LOG_LIMIT {
            log.pop_front();
        }
        log.push_back(TelnetLogEntry {
            direction,
            bytes: vec![byte],
        });
    }

    fn accept_loop(self: Arc<Self>, listener: TcpListener) {
        while !self.shutdown.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let _ = stream.set_nodelay(true);
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(50)));
                    if self.telnet_escape.load(Ordering::SeqCst)
                        && let Ok(mut writer) = stream.try_clone()
                    {
                        let _ = writer.write_all(&[255, 251, 3, 255, 251, 1]);
                        let _ = writer.flush();
                    }
                    if let Ok(reader) = stream.try_clone() {
                        *lock(&self.client) = Some(stream);
                        let server = self.clone();
                        thread::spawn(move || server.client_loop(reader));
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
        self.alive.store(false, Ordering::SeqCst);
    }

    fn client_loop(self: Arc<Self>, mut stream: TcpStream) {
        let mut buf = [0u8; 256];
        let mut iac_state = 0u8;
        while !self.shutdown.load(Ordering::SeqCst) {
            match stream.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    let escape = self.telnet_escape.load(Ordering::SeqCst);
                    for &b in &buf[..n] {
                        if escape {
                            match iac_state {
                                0 => {
                                    if b == 255 {
                                        iac_state = 1;
                                    } else {
                                        self.push_byte(b);
                                    }
                                }
                                1 => iac_state = 2,
                                _ => iac_state = 0,
                            }
                        } else {
                            self.push_byte(b);
                        }
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::TimedOut => {
                    continue;
                }
                Err(_) => break,
            }
        }
    }
}

impl Drop for TelnetServer {
    fn drop(&mut self) {
        self.shutdown();
        if let Some(handle) = lock(&self.accept_thread).take() {
            let _ = handle.join();
        }
    }
}

/// Singleton registry of telnet servers keyed by port (Java `ServerHolder`).
pub struct ServerHolder {
    servers: Mutex<HashMap<u16, Arc<TelnetServer>>>,
}

impl ServerHolder {
    pub fn global() -> &'static ServerHolder {
        static HOLDER: OnceLock<ServerHolder> = OnceLock::new();
        HOLDER.get_or_init(|| ServerHolder {
            servers: Mutex::new(HashMap::new()),
        })
    }

    /// Returns the server for `port`, creating it if needed.  A reused server
    /// has its receive buffer cleared (Java `ServerHolder.getServer`).
    pub fn get_server(&self, port: u16) -> Result<Arc<TelnetServer>, TelnetError> {
        let mut map = lock(&self.servers);
        if let Some(server) = map.get(&port)
            && server.is_alive()
        {
            server.delete_all();
            return Ok(server.clone());
        }
        map.remove(&port);
        let server = TelnetServer::bind(port)?;
        map.insert(port, server.clone());
        Ok(server)
    }

    pub fn release(&self, port: u16) {
        if let Some(server) = lock(&self.servers).remove(&port) {
            server.shutdown();
        }
    }

    pub fn clear(&self) {
        let servers: Vec<_> = lock(&self.servers).drain().map(|(_, s)| s).collect();
        for server in servers {
            server.shutdown();
        }
    }

    pub fn ports(&self) -> Vec<u16> {
        let mut ports: Vec<u16> = lock(&self.servers).keys().copied().collect();
        ports.sort_unstable();
        ports
    }
}

/// Java `Telnet` node adapter.
pub struct TelnetNode {
    data_in: SignalId,
    clk: SignalId,
    wr: SignalId,
    rd: SignalId,
    out: SignalId,
    avail: SignalId,
    server: Arc<TelnetServer>,
    last_clock: bool,
    read_enable: bool,
}

impl TelnetNode {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        data_in: SignalId,
        clk: SignalId,
        wr: SignalId,
        rd: SignalId,
        out: SignalId,
        avail: SignalId,
        server: Arc<TelnetServer>,
    ) -> Self {
        Self {
            data_in,
            clk,
            wr,
            rd,
            out,
            avail,
            server,
            last_clock: false,
            read_enable: false,
        }
    }

    /// Binds (or reuses) the server for `port` via [`ServerHolder`].
    #[allow(clippy::too_many_arguments)]
    pub fn bind(
        port: u16,
        data_in: SignalId,
        clk: SignalId,
        wr: SignalId,
        rd: SignalId,
        out: SignalId,
        avail: SignalId,
    ) -> Result<(Self, Arc<TelnetServer>), TelnetError> {
        let server = ServerHolder::global().get_server(port)?;
        Ok((
            Self::new(data_in, clk, wr, rd, out, avail, server.clone()),
            server,
        ))
    }

    pub fn server(&self) -> Arc<TelnetServer> {
        self.server.clone()
    }
}

impl Node for TelnetNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        check_bits(&signals[self.data_in], 8)?;
        check_bits(&signals[self.clk], 1)?;
        check_bits(&signals[self.wr], 1)?;
        check_bits(&signals[self.rd], 1)?;
        let clock = signals[self.clk].get_bool();
        self.read_enable = signals[self.rd].get_bool();
        if clock && !self.last_clock {
            if signals[self.wr].get_bool() {
                self.server
                    .send((signals[self.data_in].get_value() & 0xFF) as u8);
            }
            if self.read_enable {
                self.server.delete_oldest();
            }
        }
        self.last_clock = clock;
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        if self.read_enable {
            let value = self.server.peek().map(u64::from).unwrap_or(0xFF);
            ctx.set(signals, self.out, value)?;
        } else {
            ctx.set_high_z(signals, self.out)?;
        }
        ctx.set_bool(signals, self.avail, self.server.has_data())?;
        Ok(())
    }

    fn has_state(&self) -> bool {
        true
    }
}

// ---------------------------------------------------------------------------
// MIDI
// ---------------------------------------------------------------------------

/// One MIDI event emitted by the `MIDI` component.  `channel` is 1-based.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MidiEvent {
    NoteOn { channel: u8, note: u8, velocity: u8 },
    NoteOff { channel: u8, note: u8 },
    ProgramChange { channel: u8, program: u8 },
}

/// Shared event log used by [`MidiNode`] and [`NullMidiBackend`].
pub type MidiEventLog = Arc<Mutex<Vec<MidiEvent>>>;

/// Runtime handle to a MIDI component's event log and configuration.
#[derive(Clone, Debug)]
pub struct MidiHandle {
    log: MidiEventLog,
    available: bool,
    config: MidiConfig,
    backend: String,
    device: Option<String>,
}

impl MidiHandle {
    pub fn new(log: MidiEventLog, available: bool, config: MidiConfig) -> Self {
        Self {
            log,
            available,
            config,
            backend: "null".to_string(),
            device: None,
        }
    }

    pub fn new_with_backend(
        log: MidiEventLog,
        available: bool,
        config: MidiConfig,
        backend: impl Into<String>,
        device: Option<String>,
    ) -> Self {
        Self {
            log,
            available,
            config,
            backend: backend.into(),
            device,
        }
    }

    /// Backend identifier (`"winmm"` for the real Windows device, `"null"`
    /// for the silent fallback).
    pub fn backend(&self) -> &str {
        &self.backend
    }

    /// Output device name when a real MIDI device is open.
    pub fn device(&self) -> Option<&str> {
        self.device.as_deref()
    }

    pub fn events(&self) -> Vec<MidiEvent> {
        lock(&self.log).clone()
    }

    pub fn clear(&self) {
        lock(&self.log).clear();
    }

    pub fn is_available(&self) -> bool {
        self.available
    }

    pub fn config(&self) -> &MidiConfig {
        &self.config
    }

    pub fn snapshot(&self) -> MidiSnapshot {
        MidiSnapshot {
            available: self.available,
            channel: self.config.channel,
            instrument: self.config.instrument.clone(),
            prog_change: self.config.prog_change,
            events: self.events(),
            backend: self.backend.clone(),
            device: self.device.clone(),
        }
    }
}

/// MIDI configuration / runtime errors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MidiError {
    InvalidChannel(u8),
    InvalidInstrument(String),
    Unavailable(String),
}

impl fmt::Display for MidiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MidiError::InvalidChannel(channel) => {
                write!(f, "MIDI channel {channel} is not available")
            }
            MidiError::InvalidInstrument(instrument) => {
                write!(f, "MIDI instrument {instrument} is not available")
            }
            MidiError::Unavailable(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for MidiError {}

/// Platform MIDI backend.  The default implementation is
/// [`NullMidiBackend`], which degrades gracefully when no MIDI device is
/// available.
pub trait MidiBackend {
    fn is_available(&self) -> bool {
        true
    }

    fn note_on(&mut self, channel: u8, note: u8, velocity: u8);
    fn note_off(&mut self, channel: u8, note: u8);
    fn program_change(&mut self, channel: u8, program: u8);

    fn set_instrument(&mut self, _channel: u8, _instrument: &str) -> Result<(), MidiError> {
        Ok(())
    }
}

/// Graceful-degradation backend: records every event and reports whether a
/// real device would be available.  It never fails, so a circuit containing a
/// `MIDI` component still simulates on machines without MIDI hardware.
#[derive(Clone, Debug)]
pub struct NullMidiBackend {
    log: Arc<Mutex<Vec<MidiEvent>>>,
    available: bool,
}

impl Default for NullMidiBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl NullMidiBackend {
    pub fn new() -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            available: false,
        }
    }

    /// A backend that behaves like an available device while still recording
    /// events (useful for tests and headless runs).
    pub fn recording() -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            available: true,
        }
    }

    pub fn with_log(log: Arc<Mutex<Vec<MidiEvent>>>, available: bool) -> Self {
        Self { log, available }
    }

    pub fn log(&self) -> Arc<Mutex<Vec<MidiEvent>>> {
        self.log.clone()
    }

    pub fn events(&self) -> Vec<MidiEvent> {
        lock(&self.log).clone()
    }
}

impl MidiBackend for NullMidiBackend {
    fn is_available(&self) -> bool {
        self.available
    }

    fn note_on(&mut self, channel: u8, note: u8, velocity: u8) {
        lock(&self.log).push(MidiEvent::NoteOn {
            channel: channel + 1,
            note,
            velocity,
        });
    }

    fn note_off(&mut self, channel: u8, note: u8) {
        lock(&self.log).push(MidiEvent::NoteOff {
            channel: channel + 1,
            note,
        });
    }

    fn program_change(&mut self, channel: u8, program: u8) {
        lock(&self.log).push(MidiEvent::ProgramChange {
            channel: channel + 1,
            program,
        });
    }
}

/// Attributes of the `MIDI` component (`midiChannel`, `midiInstrument`,
/// `midiProgChange`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MidiConfig {
    pub channel: u8,
    pub instrument: String,
    pub prog_change: bool,
}

impl MidiConfig {
    pub fn new(
        channel: u8,
        instrument: impl Into<String>,
        prog_change: bool,
    ) -> Result<Self, MidiError> {
        if !(1..=16).contains(&channel) {
            return Err(MidiError::InvalidChannel(channel));
        }
        Ok(Self {
            channel,
            instrument: instrument.into(),
            prog_change,
        })
    }

    pub fn channel_index(&self) -> u8 {
        self.channel - 1
    }
}

impl Default for MidiConfig {
    fn default() -> Self {
        Self {
            channel: 1,
            instrument: String::new(),
            prog_change: false,
        }
    }
}

/// Pure state machine of Java `MIDI`.
#[derive(Clone, Debug)]
pub struct Midi {
    config: MidiConfig,
    last_clock: bool,
    events: Vec<MidiEvent>,
}

impl Midi {
    pub fn new(config: MidiConfig) -> Result<Self, MidiError> {
        if !(1..=16).contains(&config.channel) {
            return Err(MidiError::InvalidChannel(config.channel));
        }
        Ok(Self {
            config,
            last_clock: false,
            events: Vec::new(),
        })
    }

    pub fn config(&self) -> &MidiConfig {
        &self.config
    }

    pub fn events(&self) -> &[MidiEvent] {
        &self.events
    }

    fn push_event(&mut self, event: MidiEvent) {
        if self.events.len() < 4096 {
            self.events.push(event);
        }
    }

    /// Samples `N`, `V`, `OnOff`, optional `PC`, `en` and `C`.
    #[allow(clippy::too_many_arguments)]
    pub fn read_inputs(
        &mut self,
        note: u64,
        volume: u64,
        on_off: bool,
        prog_change: bool,
        en: bool,
        clock: bool,
        backend: &mut dyn MidiBackend,
    ) {
        let cl = clock;
        if !self.last_clock && cl && en {
            let note = (note & 0x7F) as u8;
            if self.config.prog_change && prog_change {
                backend.program_change(self.config.channel_index(), note);
                self.push_event(MidiEvent::ProgramChange {
                    channel: self.config.channel,
                    program: note,
                });
            } else if on_off {
                let velocity = (volume & 0x7F) as u8;
                backend.note_on(self.config.channel_index(), note, velocity);
                self.push_event(MidiEvent::NoteOn {
                    channel: self.config.channel,
                    note,
                    velocity,
                });
            } else {
                backend.note_off(self.config.channel_index(), note);
                self.push_event(MidiEvent::NoteOff {
                    channel: self.config.channel,
                    note,
                });
            }
        }
        self.last_clock = cl;
    }
}

/// Java `MIDI` node adapter.
pub struct MidiNode {
    note: SignalId,
    volume: SignalId,
    on_off: SignalId,
    prog_change: Option<SignalId>,
    en: SignalId,
    clock: SignalId,
    midi: Midi,
    backend: Box<dyn MidiBackend>,
}

impl MidiNode {
    pub fn new(config: MidiConfig, backend: Box<dyn MidiBackend>) -> Result<Self, MidiError> {
        let midi = Midi::new(config)?;
        Ok(Self {
            note: 0,
            volume: 0,
            on_off: 0,
            prog_change: None,
            en: 0,
            clock: 0,
            midi,
            backend,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn with_pins(
        config: MidiConfig,
        backend: Box<dyn MidiBackend>,
        note: SignalId,
        volume: SignalId,
        on_off: SignalId,
        prog_change: Option<SignalId>,
        en: SignalId,
        clock: SignalId,
    ) -> Result<Self, MidiError> {
        let mut node = Self::new(config, backend)?;
        node.note = note;
        node.volume = volume;
        node.on_off = on_off;
        node.prog_change = prog_change;
        node.en = en;
        node.clock = clock;
        Ok(node)
    }

    /// Creates a node backed by [`NullMidiBackend`] and returns its event log.
    #[allow(clippy::too_many_arguments)]
    pub fn null(
        config: MidiConfig,
        note: SignalId,
        volume: SignalId,
        on_off: SignalId,
        prog_change: Option<SignalId>,
        en: SignalId,
        clock: SignalId,
    ) -> Result<(Self, MidiEventLog), MidiError> {
        let backend = NullMidiBackend::new();
        let log = backend.log();
        let node = Self::with_pins(
            config,
            Box::new(backend),
            note,
            volume,
            on_off,
            prog_change,
            en,
            clock,
        )?;
        Ok((node, log))
    }

    /// Like [`MidiNode::null`] but returns a [`MidiHandle`] carrying the
    /// event log, availability flag and configuration for the GUI.
    #[allow(clippy::too_many_arguments)]
    pub fn null_with_handle(
        config: MidiConfig,
        note: SignalId,
        volume: SignalId,
        on_off: SignalId,
        prog_change: Option<SignalId>,
        en: SignalId,
        clock: SignalId,
    ) -> Result<(Self, MidiHandle), MidiError> {
        let backend = NullMidiBackend::new();
        let log = backend.log();
        let available = backend.is_available();
        let handle = MidiHandle::new(log, available, config.clone());
        let node = Self::with_pins(
            config,
            Box::new(backend),
            note,
            volume,
            on_off,
            prog_change,
            en,
            clock,
        )?;
        Ok((node, handle))
    }

    /// Like [`MidiNode::null_with_handle`] but opens the platform MIDI
    /// backend (Windows `winmm`) and falls back to [`NullMidiBackend`] when no
    /// device is available.
    #[allow(clippy::too_many_arguments)]
    pub fn system_with_handle(
        config: MidiConfig,
        note: SignalId,
        volume: SignalId,
        on_off: SignalId,
        prog_change: Option<SignalId>,
        en: SignalId,
        clock: SignalId,
    ) -> Result<(Self, MidiHandle), MidiError> {
        let (backend, info) = crate::midi::default_midi_backend();
        let log: MidiEventLog = Arc::new(Mutex::new(Vec::new()));
        let handle = MidiHandle::new_with_backend(
            log,
            info.available,
            config.clone(),
            info.backend,
            info.device,
        );
        let node = Self::with_pins(
            config,
            backend,
            note,
            volume,
            on_off,
            prog_change,
            en,
            clock,
        )?;
        Ok((node, handle))
    }

    pub fn is_available(&self) -> bool {
        self.backend.is_available()
    }

    pub fn events(&self) -> &[MidiEvent] {
        self.midi.events()
    }
}

impl Node for MidiNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        check_bits(&signals[self.note], 7)?;
        check_bits(&signals[self.volume], 7)?;
        check_bits(&signals[self.on_off], 1)?;
        check_bits(&signals[self.en], 1)?;
        check_bits(&signals[self.clock], 1)?;
        let pc = match self.prog_change {
            Some(id) => {
                check_bits(&signals[id], 1)?;
                signals[id].get_bool()
            }
            None => false,
        };
        let note = signals[self.note].get_value();
        let volume = signals[self.volume].get_value();
        let on_off = signals[self.on_off].get_bool();
        let en = signals[self.en].get_bool();
        let clock = signals[self.clock].get_bool();
        self.midi
            .read_inputs(note, volume, on_off, pc, en, clock, self.backend.as_mut());
        Ok(())
    }

    fn write(&mut self, _signals: &mut [Signal], _ctx: &mut WriteCtx) -> CoreResult<()> {
        Ok(())
    }

    fn has_state(&self) -> bool {
        true
    }
}

// ---------------------------------------------------------------------------
// Rotary encoder
// ---------------------------------------------------------------------------

/// Pure model of the rotary encoder shape: 16 angular steps per half turn,
/// Gray-coded outputs `A`/`B`, plus a push button.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RotEncoder {
    state: i32,
    button: bool,
}

impl RotEncoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn state(&self) -> i32 {
        self.state
    }

    pub fn set_state(&mut self, state: i32) {
        self.state = state;
    }

    pub fn rotate(&mut self, delta: i32) {
        self.state = self.state.wrapping_add(delta);
    }

    /// `(A, B)` outputs: `a = (state & 2) != 0`, `b = ((state + 1) & 2) != 0`.
    pub fn outputs(&self) -> (bool, bool) {
        let a = (self.state & 2) != 0;
        let b = ((self.state + 1) & 2) != 0;
        (a, b)
    }

    pub fn angle_radians(&self) -> f64 {
        self.state as f64 / 16.0 * std::f64::consts::PI
    }

    pub fn angle_degrees(&self) -> f64 {
        self.state as f64 / 16.0 * 180.0
    }

    pub fn press(&mut self) {
        self.button = true;
    }

    pub fn release(&mut self) {
        self.button = false;
    }

    pub fn button_pressed(&self) -> bool {
        self.button
    }

    /// Snapshot of the encoder state, outputs and button.
    pub fn snapshot(&self) -> RotEncoderSnapshot {
        RotEncoderSnapshot {
            state: self.state,
            outputs: self.outputs(),
            button: self.button,
            angle_degrees: self.angle_degrees(),
        }
    }
}

/// Decodes a quadrature `A`/`B` signal pair into direction steps.
#[derive(Clone, Debug, Default)]
pub struct QuadratureDecoder {
    last: Option<(bool, bool)>,
    position: i32,
}

impl QuadratureDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn position(&self) -> i32 {
        self.position
    }

    pub fn reset(&mut self) {
        self.last = None;
        self.position = 0;
    }

    /// Feeds one `(A, B)` sample.  Returns `Some(+1)`/`Some(-1)` on a valid
    /// single-step transition, `None` when unchanged or invalid.
    pub fn update(&mut self, a: bool, b: bool) -> Option<i8> {
        let Some((pa, pb)) = self.last else {
            self.last = Some((a, b));
            return None;
        };
        if (pa, pb) == (a, b) {
            return None;
        }
        let delta = match (pa, pb, a, b) {
            (false, false, false, true)
            | (false, true, true, true)
            | (true, true, true, false)
            | (true, false, false, false) => 1,
            (false, false, true, false)
            | (true, false, true, true)
            | (true, true, false, true)
            | (false, true, false, false) => -1,
            _ => 0,
        };
        self.last = Some((a, b));
        if delta != 0 {
            self.position += i32::from(delta);
            Some(delta)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RotEncoderSignals {
    a: SignalId,
    b: SignalId,
    button: Option<SignalId>,
}

/// Shared handle to a [`RotEncoder`].
///
/// Java's `RotEncoder` element has no input pins: its shape directly sets the
/// `A`/`B` output `ObservableValue`s inside `modelSync.modify(...)`.  The
/// handle mirrors that by remembering the attached output signals so the GUI
/// can call [`RotEncoderHandle::drive_model`] after rotating.
#[derive(Clone, Debug, Default)]
pub struct RotEncoderHandle {
    encoder: Arc<Mutex<RotEncoder>>,
    signals: Arc<Mutex<Option<RotEncoderSignals>>>,
}

impl RotEncoderHandle {
    pub fn new() -> Self {
        Self {
            encoder: Arc::new(Mutex::new(RotEncoder::new())),
            signals: Arc::new(Mutex::new(None)),
        }
    }

    fn with_signals(a: SignalId, b: SignalId, button: Option<SignalId>) -> Self {
        let handle = Self::new();
        handle.attach_signals(a, b, button);
        handle
    }

    fn attach_signals(&self, a: SignalId, b: SignalId, button: Option<SignalId>) {
        *lock(&self.signals) = Some(RotEncoderSignals { a, b, button });
    }

    /// Output signals `(A, B)` when this handle is attached to a node.
    pub fn output_signals(&self) -> Option<(SignalId, SignalId)> {
        lock(&self.signals).map(|s| (s.a, s.b))
    }

    pub fn rotate(&self, delta: i32) {
        lock(&self.encoder).rotate(delta);
    }

    pub fn set_state(&self, state: i32) {
        lock(&self.encoder).set_state(state);
    }

    pub fn state(&self) -> i32 {
        lock(&self.encoder).state()
    }

    pub fn outputs(&self) -> (bool, bool) {
        lock(&self.encoder).outputs()
    }

    pub fn press(&self) {
        lock(&self.encoder).press();
    }

    pub fn release(&self) {
        lock(&self.encoder).release();
    }

    pub fn button_pressed(&self) -> bool {
        lock(&self.encoder).button_pressed()
    }

    pub fn angle_degrees(&self) -> f64 {
        lock(&self.encoder).angle_degrees()
    }

    pub fn snapshot(&self) -> RotEncoderSnapshot {
        lock(&self.encoder).snapshot()
    }

    /// Drives the attached model output signals directly (the Rust equivalent
    /// of Java `RotEncoderShape` calling `ioState.getOutput(i).setBool(...)`
    /// inside `modelSync.modify`).  Because the element has no input pins the
    /// node is only stepped once during `init`; this method publishes later
    /// rotations to the model.  Returns `Ok(false)` when the handle is not
    /// attached to a node.
    pub fn drive_model(&self, model: &mut Model) -> CoreResult<bool> {
        let Some(signals) = *lock(&self.signals) else {
            return Ok(false);
        };
        let (a, b, button) = {
            let enc = lock(&self.encoder);
            let (a, b) = enc.outputs();
            (a, b, enc.button_pressed())
        };
        model.drive(signals.a, u64::from(a), 0)?;
        model.drive(signals.b, u64::from(b), 0)?;
        if let Some(id) = signals.button {
            model.drive(id, u64::from(button), 0)?;
        }
        Ok(true)
    }
}

/// Java `RotEncoder` node adapter.  The optional `button` output is a host
/// extension; the Java element only has `A` and `B`.
pub struct RotEncoderNode {
    a: SignalId,
    b: SignalId,
    button: Option<SignalId>,
    encoder: RotEncoderHandle,
}

impl RotEncoderNode {
    pub fn new(a: SignalId, b: SignalId, button: Option<SignalId>) -> (Self, RotEncoderHandle) {
        let handle = RotEncoderHandle::with_signals(a, b, button);
        (
            Self {
                a,
                b,
                button,
                encoder: handle.clone(),
            },
            handle,
        )
    }

    pub fn with_handle(
        a: SignalId,
        b: SignalId,
        button: Option<SignalId>,
        encoder: RotEncoderHandle,
    ) -> Self {
        encoder.attach_signals(a, b, button);
        Self {
            a,
            b,
            button,
            encoder,
        }
    }

    pub fn handle(&self) -> RotEncoderHandle {
        self.encoder.clone()
    }
}

impl Node for RotEncoderNode {
    fn read(&mut self, _signals: &[Signal]) -> CoreResult<()> {
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        let (a, b, button) = {
            let enc = lock(&self.encoder.encoder);
            let (a, b) = enc.outputs();
            (a, b, enc.button_pressed())
        };
        ctx.set_bool(signals, self.a, a)?;
        ctx.set_bool(signals, self.b, b)?;
        if let Some(id) = self.button {
            ctx.set_bool(signals, id, button)?;
        }
        Ok(())
    }

    fn has_state(&self) -> bool {
        true
    }
}

// ---------------------------------------------------------------------------
// Stepper motors
// ---------------------------------------------------------------------------

/// Steps for a full revolution (Java `StepperMotorUnipolar.STEPS`).
pub const STEPPER_STEPS: i32 = 72;

/// Variant of a stepper motor snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepperKind {
    Unipolar,
    Bipolar,
}
const SWITCH_SIZE: i32 = 2;

const STATE_VALID: [bool; 16] = [
    false, true, true, true, true, false, true, false, true, true, false, false, true, false,
    false, false,
];

const STEP_TABLE: [[i32; 16]; 16] = [
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 2, 1, 0, 0, 0, 0, -2, -1, 0, 0, 0, 0, 0, 0],
    [0, -2, 0, -1, 2, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, -1, 1, 0, 0, 0, 2, 0, 0, -2, 0, 0, 0, 0, 0, 0],
    [0, 0, -2, 0, 0, 0, -1, 0, 2, 0, 0, 0, 1, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, -1, -2, 1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 2, 0, 0, -2, 0, 0, 0, 0, 1, 0, 0, -1, 0, 0, 0],
    [0, 1, 0, 2, 0, 0, 0, 0, -1, 0, 0, 0, -2, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, -1, 0, -2, 0, 1, 2, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
];

/// A 1-bit signal value with its high-Z flag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BitValue {
    pub value: bool,
    pub high_z: bool,
}

impl BitValue {
    pub const fn new(value: bool, high_z: bool) -> Self {
        Self { value, high_z }
    }

    pub const fn low() -> Self {
        Self {
            value: false,
            high_z: false,
        }
    }

    pub const fn high() -> Self {
        Self {
            value: true,
            high_z: false,
        }
    }

    pub const fn high_z() -> Self {
        Self {
            value: false,
            high_z: true,
        }
    }

    pub fn from_signal(signal: &Signal) -> Self {
        Self {
            value: signal.get_bool(),
            high_z: signal.is_high_z(),
        }
    }
}

/// Shared position/error state of both stepper motor variants.
#[derive(Clone, Debug)]
pub struct StepperMotorState {
    pos: i32,
    last_state: usize,
    sequence_error: i32,
    state_error: bool,
    invert_out: bool,
}

impl StepperMotorState {
    pub fn new(invert_out: bool) -> Self {
        Self {
            pos: 0,
            last_state: 0,
            sequence_error: 0,
            state_error: false,
            invert_out,
        }
    }

    /// Advances the motor for one sampled phase state (`0..=15`).
    pub fn step(&mut self, state: u8, reverse: bool) {
        let state = (state & 0x0F) as usize;
        let step = STEP_TABLE[self.last_state][state];
        if reverse {
            self.pos -= step;
        } else {
            self.pos += step;
        }
        if self.pos < 0 {
            self.pos += STEPPER_STEPS;
        } else if self.pos >= STEPPER_STEPS {
            self.pos -= STEPPER_STEPS;
        }

        let state_valid = STATE_VALID[state];
        if step == 0 && STATE_VALID[self.last_state] && state_valid {
            self.sequence_error += 8;
            if self.sequence_error > 8 {
                self.sequence_error = 8;
            }
        } else if self.sequence_error > 0 {
            self.sequence_error -= 1;
        }

        self.state_error = state != 0 && !state_valid;
        if state_valid {
            self.last_state = state;
        }
    }

    pub fn pos(&self) -> i32 {
        self.pos
    }

    pub fn angle_degrees(&self) -> f64 {
        self.pos as f64 * 360.0 / STEPPER_STEPS as f64
    }

    pub fn angle_radians(&self) -> f64 {
        self.pos as f64 * std::f64::consts::TAU / STEPPER_STEPS as f64
    }

    /// `(S0, S1)` limit switch outputs.
    pub fn outputs(&self) -> (bool, bool) {
        let s0 =
            self.invert_out ^ (self.pos < SWITCH_SIZE || self.pos > STEPPER_STEPS - SWITCH_SIZE);
        let s1 = self.invert_out
            ^ (self.pos > STEPPER_STEPS / 2 - SWITCH_SIZE
                && self.pos < STEPPER_STEPS / 2 + SWITCH_SIZE);
        (s0, s1)
    }

    pub fn is_error(&self) -> bool {
        self.sequence_error > 0 || self.state_error
    }

    pub fn sequence_error(&self) -> i32 {
        self.sequence_error
    }

    pub fn state_error(&self) -> bool {
        self.state_error
    }

    pub fn last_state(&self) -> u8 {
        self.last_state as u8
    }

    pub fn invert_out(&self) -> bool {
        self.invert_out
    }
}

/// Pure model of Java `StepperMotorUnipolar`.
#[derive(Clone, Debug)]
pub struct StepperMotorUnipolar {
    state: StepperMotorState,
    phases: [BitValue; 4],
    com: BitValue,
}

impl StepperMotorUnipolar {
    pub fn new(invert_out: bool) -> Self {
        Self {
            state: StepperMotorState::new(invert_out),
            phases: [BitValue::low(); 4],
            com: BitValue::low(),
        }
    }

    pub fn state(&self) -> &StepperMotorState {
        &self.state
    }

    pub fn pos(&self) -> i32 {
        self.state.pos()
    }

    pub fn angle_degrees(&self) -> f64 {
        self.state.angle_degrees()
    }

    pub fn angle_radians(&self) -> f64 {
        self.state.angle_radians()
    }

    pub fn outputs(&self) -> (bool, bool) {
        self.state.outputs()
    }

    pub fn is_error(&self) -> bool {
        self.state.is_error()
    }

    /// Energised phase bit mask (`P0` = bit 0 … `P3` = bit 3).
    pub fn coil_state_bits(&self) -> u8 {
        if self.com.high_z {
            return 0;
        }
        let com_in = self.com.value;
        let mut state = 0u8;
        for (i, phase) in self.phases.iter().enumerate() {
            if !phase.high_z && phase.value != com_in {
                state |= 1 << i;
            }
        }
        state
    }

    pub fn coil_states(&self) -> [bool; 4] {
        let bits = self.coil_state_bits();
        [bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, bits & 8 != 0]
    }

    /// Snapshot of the motor position, outputs and energised coils.
    pub fn snapshot(&self) -> StepperSnapshot {
        StepperSnapshot {
            kind: StepperKind::Unipolar,
            pos: self.pos(),
            angle_degrees: self.angle_degrees(),
            outputs: self.outputs(),
            error: self.is_error(),
            sequence_error: self.state.sequence_error(),
            state_error: self.state.state_error(),
            last_state: self.state.last_state(),
            invert_out: self.state.invert_out(),
            coil_bits: self.coil_state_bits(),
            coil_states: self.coil_states(),
            coil_state: CoilState::default(),
        }
    }

    pub fn read_inputs(
        &mut self,
        p0: BitValue,
        p1: BitValue,
        p2: BitValue,
        p3: BitValue,
        com: BitValue,
    ) {
        self.phases = [p0, p1, p2, p3];
        self.com = com;
        let state = self.coil_state_bits();
        let reverse = com.value;
        self.state.step(state, reverse);
    }
}

/// Coil polarity of the bipolar motor (`-1`, `0` or `+1` per winding).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CoilState {
    pub a: i8,
    pub b: i8,
}

/// Pure model of Java `StepperMotorBipolar`.
#[derive(Clone, Debug)]
pub struct StepperMotorBipolar {
    state: StepperMotorState,
    a_plus: BitValue,
    a_minus: BitValue,
    b_plus: BitValue,
    b_minus: BitValue,
}

impl StepperMotorBipolar {
    pub fn new(invert_out: bool) -> Self {
        Self {
            state: StepperMotorState::new(invert_out),
            a_plus: BitValue::low(),
            a_minus: BitValue::low(),
            b_plus: BitValue::low(),
            b_minus: BitValue::low(),
        }
    }

    pub fn state(&self) -> &StepperMotorState {
        &self.state
    }

    pub fn pos(&self) -> i32 {
        self.state.pos()
    }

    pub fn angle_degrees(&self) -> f64 {
        self.state.angle_degrees()
    }

    pub fn angle_radians(&self) -> f64 {
        self.state.angle_radians()
    }

    pub fn outputs(&self) -> (bool, bool) {
        self.state.outputs()
    }

    pub fn is_error(&self) -> bool {
        self.state.is_error()
    }

    fn coil(plus: BitValue, minus: BitValue) -> i8 {
        if !plus.high_z && !minus.high_z {
            if plus.value && !minus.value {
                return 1;
            }
            if !plus.value && minus.value {
                return -1;
            }
        }
        0
    }

    pub fn coil_state(&self) -> CoilState {
        CoilState {
            a: Self::coil(self.a_plus, self.a_minus),
            b: Self::coil(self.b_plus, self.b_minus),
        }
    }

    pub fn coil_state_bits(&self) -> u8 {
        let c = self.coil_state();
        let mut state = 0u8;
        if c.a < 0 {
            state |= 1;
        }
        if c.a > 0 {
            state |= 4;
        }
        if c.b < 0 {
            state |= 2;
        }
        if c.b > 0 {
            state |= 8;
        }
        state
    }

    /// Snapshot of the motor position, outputs and winding polarities.
    pub fn snapshot(&self) -> StepperSnapshot {
        StepperSnapshot {
            kind: StepperKind::Bipolar,
            pos: self.pos(),
            angle_degrees: self.angle_degrees(),
            outputs: self.outputs(),
            error: self.is_error(),
            sequence_error: self.state.sequence_error(),
            state_error: self.state.state_error(),
            last_state: self.state.last_state(),
            invert_out: self.state.invert_out(),
            coil_bits: self.coil_state_bits(),
            coil_states: [false; 4],
            coil_state: self.coil_state(),
        }
    }

    pub fn read_inputs(
        &mut self,
        a_plus: BitValue,
        a_minus: BitValue,
        b_plus: BitValue,
        b_minus: BitValue,
    ) {
        self.a_plus = a_plus;
        self.a_minus = a_minus;
        self.b_plus = b_plus;
        self.b_minus = b_minus;
        let state = self.coil_state_bits();
        self.state.step(state, false);
    }
}

/// Java `StepperMotorUnipolar` node adapter.
pub struct StepperMotorUnipolarNode {
    phases: [SignalId; 4],
    com: SignalId,
    s0: SignalId,
    s1: SignalId,
    motor: Arc<Mutex<StepperMotorUnipolar>>,
}

impl StepperMotorUnipolarNode {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        p0: SignalId,
        p1: SignalId,
        p2: SignalId,
        p3: SignalId,
        com: SignalId,
        s0: SignalId,
        s1: SignalId,
        invert_out: bool,
    ) -> (Self, Arc<Mutex<StepperMotorUnipolar>>) {
        let motor = Arc::new(Mutex::new(StepperMotorUnipolar::new(invert_out)));
        (
            Self {
                phases: [p0, p1, p2, p3],
                com,
                s0,
                s1,
                motor: motor.clone(),
            },
            motor,
        )
    }

    pub fn handle(&self) -> Arc<Mutex<StepperMotorUnipolar>> {
        self.motor.clone()
    }
}

impl Node for StepperMotorUnipolarNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        for id in self.phases.into_iter().chain(std::iter::once(self.com)) {
            check_bits(&signals[id], 1)?;
        }
        let p = [
            BitValue::from_signal(&signals[self.phases[0]]),
            BitValue::from_signal(&signals[self.phases[1]]),
            BitValue::from_signal(&signals[self.phases[2]]),
            BitValue::from_signal(&signals[self.phases[3]]),
        ];
        let com = BitValue::from_signal(&signals[self.com]);
        lock(&self.motor).read_inputs(p[0], p[1], p[2], p[3], com);
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        let (s0, s1) = lock(&self.motor).outputs();
        ctx.set_bool(signals, self.s0, s0)?;
        ctx.set_bool(signals, self.s1, s1)?;
        Ok(())
    }

    fn has_state(&self) -> bool {
        true
    }
}

/// Java `StepperMotorBipolar` node adapter.
pub struct StepperMotorBipolarNode {
    a_plus: SignalId,
    a_minus: SignalId,
    b_plus: SignalId,
    b_minus: SignalId,
    s0: SignalId,
    s1: SignalId,
    motor: Arc<Mutex<StepperMotorBipolar>>,
}

impl StepperMotorBipolarNode {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        a_plus: SignalId,
        a_minus: SignalId,
        b_plus: SignalId,
        b_minus: SignalId,
        s0: SignalId,
        s1: SignalId,
        invert_out: bool,
    ) -> (Self, Arc<Mutex<StepperMotorBipolar>>) {
        let motor = Arc::new(Mutex::new(StepperMotorBipolar::new(invert_out)));
        (
            Self {
                a_plus,
                a_minus,
                b_plus,
                b_minus,
                s0,
                s1,
                motor: motor.clone(),
            },
            motor,
        )
    }

    pub fn handle(&self) -> Arc<Mutex<StepperMotorBipolar>> {
        self.motor.clone()
    }
}

impl Node for StepperMotorBipolarNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        for id in [self.a_plus, self.a_minus, self.b_plus, self.b_minus] {
            check_bits(&signals[id], 1)?;
        }
        let a_plus = BitValue::from_signal(&signals[self.a_plus]);
        let a_minus = BitValue::from_signal(&signals[self.a_minus]);
        let b_plus = BitValue::from_signal(&signals[self.b_plus]);
        let b_minus = BitValue::from_signal(&signals[self.b_minus]);
        lock(&self.motor).read_inputs(a_plus, a_minus, b_plus, b_minus);
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        let (s0, s1) = lock(&self.motor).outputs();
        ctx.set_bool(signals, self.s0, s0)?;
        ctx.set_bool(signals, self.s1, s1)?;
        Ok(())
    }

    fn has_state(&self) -> bool {
        true
    }
}

// ---------------------------------------------------------------------------
// Runtime handles and snapshots for the GUI
// ---------------------------------------------------------------------------

/// Kind of a peripheral element.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PeripheralKind {
    Terminal,
    Keyboard,
    Vga,
    GraphicCard,
    LedMatrix,
    Telnet,
    Midi,
    RotEncoder,
    StepperMotorUnipolar,
    StepperMotorBipolar,
}

impl PeripheralKind {
    pub const ALL: [PeripheralKind; 10] = [
        PeripheralKind::Terminal,
        PeripheralKind::Keyboard,
        PeripheralKind::Vga,
        PeripheralKind::GraphicCard,
        PeripheralKind::LedMatrix,
        PeripheralKind::Telnet,
        PeripheralKind::Midi,
        PeripheralKind::RotEncoder,
        PeripheralKind::StepperMotorUnipolar,
        PeripheralKind::StepperMotorBipolar,
    ];

    /// Java element name (`Terminal`, `Keyboard`, ...).
    pub fn element_name(self) -> &'static str {
        match self {
            PeripheralKind::Terminal => "Terminal",
            PeripheralKind::Keyboard => "Keyboard",
            PeripheralKind::Vga => "VGA",
            PeripheralKind::GraphicCard => "GraphicCard",
            PeripheralKind::LedMatrix => "LedMatrix",
            PeripheralKind::Telnet => "Telnet",
            PeripheralKind::Midi => "MIDI",
            PeripheralKind::RotEncoder => "RotEncoder",
            PeripheralKind::StepperMotorUnipolar => "StepperMotorUnipolar",
            PeripheralKind::StepperMotorBipolar => "StepperMotorBipolar",
        }
    }

    pub fn from_element_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.element_name() == name)
    }
}

/// Snapshot of a terminal's visible state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalSnapshot {
    pub text: String,
    pub width: usize,
    pub height: usize,
    pub cursor_line: usize,
    pub cursor_col: usize,
    pub pos: i32,
    /// `true` for `TerminalScreen`, `false` for `ConsoleTerminal`.
    pub screen: bool,
}

/// Snapshot of a keyboard's queue and current outputs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyboardSnapshot {
    pub queue: Vec<u16>,
    pub text: String,
    pub data: Option<u16>,
    pub available: bool,
}

/// Snapshot of a VGA frame buffer and timing state.
#[derive(Clone, Debug, PartialEq)]
pub struct VgaSnapshot {
    pub mode: Option<String>,
    pub width: usize,
    pub height: usize,
    pub x_pos: i32,
    pub y_pos: i32,
    pub line_len: i32,
    pub line_count: i32,
    pub r_bits: u32,
    /// Monotonic pixel write counter (used to skip unchanged frames).
    pub pixel_writes: u64,
    /// RGBA8 pixels (`width * height * 4`), empty until a mode is detected.
    pub rgba: Arc<Vec<u8>>,
}

/// Snapshot of a graphic card's frame buffer.
#[derive(Clone, Debug, PartialEq)]
pub struct GraphicCardSnapshot {
    pub width: usize,
    pub height: usize,
    pub bits: u32,
    /// Bank shown in the snapshot (`false` = bank 0, `true` = bank 1).
    pub bank: bool,
    pub addr: usize,
    pub ld: bool,
    pub update_count: u64,
    pub memory_len: usize,
    /// RGBA8 pixels of the selected bank (`width * height * 4`).
    pub rgba: Arc<Vec<u8>>,
}

/// Snapshot of an LED matrix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LedMatrixSnapshot {
    pub width: usize,
    pub height: usize,
    pub row_data_bits: u32,
    pub col_addr_bits: u32,
    pub color: Rgb,
    pub persist: bool,
    pub last_col: Option<usize>,
    pub data: Vec<u64>,
    /// Row-major lit flags (`y * width + x`).
    pub lit: Vec<bool>,
}

/// Snapshot of a telnet server and its traffic log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TelnetSnapshot {
    pub port: u16,
    pub alive: bool,
    pub telnet_escape: bool,
    pub buffered_len: usize,
    pub connected: bool,
    pub log: Vec<TelnetLogEntry>,
}

/// Snapshot of a MIDI component.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MidiSnapshot {
    pub available: bool,
    pub channel: u8,
    pub instrument: String,
    pub prog_change: bool,
    pub events: Vec<MidiEvent>,
    pub backend: String,
    pub device: Option<String>,
}

/// Snapshot of a rotary encoder.
#[derive(Clone, Debug, PartialEq)]
pub struct RotEncoderSnapshot {
    pub state: i32,
    pub outputs: (bool, bool),
    pub button: bool,
    pub angle_degrees: f64,
}

/// Snapshot of a stepper motor.
#[derive(Clone, Debug, PartialEq)]
pub struct StepperSnapshot {
    pub kind: StepperKind,
    pub pos: i32,
    pub angle_degrees: f64,
    pub outputs: (bool, bool),
    pub error: bool,
    pub sequence_error: i32,
    pub state_error: bool,
    pub last_state: u8,
    pub invert_out: bool,
    pub coil_bits: u8,
    /// Energised phases of a unipolar motor (`P0..P3`).
    pub coil_states: [bool; 4],
    /// Winding polarities of a bipolar motor.
    pub coil_state: CoilState,
}

/// Snapshot of any peripheral's runtime state.
#[derive(Clone, Debug, PartialEq)]
pub enum PeripheralState {
    Terminal(TerminalSnapshot),
    Keyboard(KeyboardSnapshot),
    Vga(VgaSnapshot),
    GraphicCard(GraphicCardSnapshot),
    LedMatrix(LedMatrixSnapshot),
    Telnet(TelnetSnapshot),
    Midi(MidiSnapshot),
    RotEncoder(RotEncoderSnapshot),
    StepperMotorUnipolar(StepperSnapshot),
    StepperMotorBipolar(StepperSnapshot),
}

impl PeripheralState {
    pub fn kind(&self) -> PeripheralKind {
        match self {
            PeripheralState::Terminal(_) => PeripheralKind::Terminal,
            PeripheralState::Keyboard(_) => PeripheralKind::Keyboard,
            PeripheralState::Vga(_) => PeripheralKind::Vga,
            PeripheralState::GraphicCard(_) => PeripheralKind::GraphicCard,
            PeripheralState::LedMatrix(_) => PeripheralKind::LedMatrix,
            PeripheralState::Telnet(_) => PeripheralKind::Telnet,
            PeripheralState::Midi(_) => PeripheralKind::Midi,
            PeripheralState::RotEncoder(_) => PeripheralKind::RotEncoder,
            PeripheralState::StepperMotorUnipolar(_) => PeripheralKind::StepperMotorUnipolar,
            PeripheralState::StepperMotorBipolar(_) => PeripheralKind::StepperMotorBipolar,
        }
    }
}

/// Input sent from a GUI peripheral window back into a peripheral.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeripheralInput {
    /// Append text to a terminal's display buffer.
    Terminal { label: String, text: String },
    /// Push one UTF-16 code unit into a keyboard queue.
    Keyboard { label: String, code: u16 },
    /// Push text into a keyboard queue.
    KeyboardText { label: String, text: String },
    /// Send bytes to the connected telnet client.
    Telnet { label: String, bytes: Vec<u8> },
    /// Rotate a rotary encoder by `delta` steps.
    RotEncoder { label: String, delta: i32 },
    /// Press or release the rotary encoder push button.
    RotEncoderButton { label: String, pressed: bool },
    /// Write a probe/signal value (`high_z` mask; `?`/`z` sets all bits high-Z).
    Probe {
        name: String,
        value: u64,
        high_z: u64,
    },
}

/// Shared runtime handle to a peripheral instance.
#[derive(Clone)]
pub enum PeripheralHandle {
    Terminal(TerminalHandle),
    Keyboard(KeyboardHandle),
    Vga(Arc<Mutex<Vga>>),
    GraphicCard(Arc<Mutex<GraphicCard>>),
    LedMatrix(Arc<Mutex<LedMatrix>>),
    Telnet(Arc<TelnetServer>),
    Midi(MidiHandle),
    RotEncoder(RotEncoderHandle),
    StepperMotorUnipolar(Arc<Mutex<StepperMotorUnipolar>>),
    StepperMotorBipolar(Arc<Mutex<StepperMotorBipolar>>),
}

impl fmt::Debug for PeripheralHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("PeripheralHandle")
            .field(&self.kind())
            .finish()
    }
}

impl PeripheralHandle {
    pub fn kind(&self) -> PeripheralKind {
        match self {
            PeripheralHandle::Terminal(_) => PeripheralKind::Terminal,
            PeripheralHandle::Keyboard(_) => PeripheralKind::Keyboard,
            PeripheralHandle::Vga(_) => PeripheralKind::Vga,
            PeripheralHandle::GraphicCard(_) => PeripheralKind::GraphicCard,
            PeripheralHandle::LedMatrix(_) => PeripheralKind::LedMatrix,
            PeripheralHandle::Telnet(_) => PeripheralKind::Telnet,
            PeripheralHandle::Midi(_) => PeripheralKind::Midi,
            PeripheralHandle::RotEncoder(_) => PeripheralKind::RotEncoder,
            PeripheralHandle::StepperMotorUnipolar(_) => PeripheralKind::StepperMotorUnipolar,
            PeripheralHandle::StepperMotorBipolar(_) => PeripheralKind::StepperMotorBipolar,
        }
    }

    /// Reads the current runtime state of the peripheral.
    pub fn snapshot(&self) -> PeripheralState {
        match self {
            PeripheralHandle::Terminal(h) => PeripheralState::Terminal(h.snapshot()),
            PeripheralHandle::Keyboard(h) => PeripheralState::Keyboard(h.state()),
            PeripheralHandle::Vga(h) => PeripheralState::Vga(lock(h).snapshot()),
            PeripheralHandle::GraphicCard(h) => PeripheralState::GraphicCard(lock(h).snapshot()),
            PeripheralHandle::LedMatrix(h) => PeripheralState::LedMatrix(lock(h).snapshot()),
            PeripheralHandle::Telnet(h) => PeripheralState::Telnet(h.snapshot()),
            PeripheralHandle::Midi(h) => PeripheralState::Midi(h.snapshot()),
            PeripheralHandle::RotEncoder(h) => PeripheralState::RotEncoder(h.snapshot()),
            PeripheralHandle::StepperMotorUnipolar(h) => {
                PeripheralState::StepperMotorUnipolar(lock(h).snapshot())
            }
            PeripheralHandle::StepperMotorBipolar(h) => {
                PeripheralState::StepperMotorBipolar(lock(h).snapshot())
            }
        }
    }

    /// Applies a GUI input to this handle.  Returns `true` when the input
    /// matches the handle's kind.  RotEncoder inputs only update the handle;
    /// call [`PeripheralHandle::drive_model`] afterwards to publish them to
    /// the model.
    pub fn apply_input(&self, input: &PeripheralInput) -> bool {
        match (self, input) {
            (PeripheralHandle::Terminal(h), PeripheralInput::Terminal { text, .. }) => {
                h.input_str(text);
                true
            }
            (PeripheralHandle::Keyboard(h), PeripheralInput::Keyboard { code, .. }) => {
                h.push(*code);
                true
            }
            (PeripheralHandle::Keyboard(h), PeripheralInput::KeyboardText { text, .. }) => {
                h.push_str(text);
                true
            }
            (PeripheralHandle::Telnet(h), PeripheralInput::Telnet { bytes, .. }) => {
                h.send_bytes(bytes);
                true
            }
            (PeripheralHandle::RotEncoder(h), PeripheralInput::RotEncoder { delta, .. }) => {
                h.rotate(*delta);
                true
            }
            (
                PeripheralHandle::RotEncoder(h),
                PeripheralInput::RotEncoderButton { pressed, .. },
            ) => {
                if *pressed {
                    h.press();
                } else {
                    h.release();
                }
                true
            }
            _ => false,
        }
    }

    /// Publishes directly-driven peripheral state to the model (currently
    /// only the input-less `RotEncoder`).  Returns `Ok(true)` when signals
    /// were driven.
    pub fn drive_model(&self, model: &mut Model) -> CoreResult<bool> {
        match self {
            PeripheralHandle::RotEncoder(h) => h.drive_model(model),
            _ => Ok(false),
        }
    }
}

/// A peripheral instance discovered while building a model.
#[derive(Clone, Debug)]
pub struct PeripheralInstance {
    pub kind: PeripheralKind,
    pub label: String,
    pub handle: PeripheralHandle,
}

impl PeripheralInstance {
    pub fn new(kind: PeripheralKind, label: impl Into<String>, handle: PeripheralHandle) -> Self {
        Self {
            kind,
            label: label.into(),
            handle,
        }
    }

    pub fn snapshot(&self) -> PeripheralState {
        self.handle.snapshot()
    }

    pub fn apply_input(&self, input: &PeripheralInput) -> bool {
        self.handle.apply_input(input)
    }

    pub fn drive_model(&self, model: &mut Model) -> CoreResult<bool> {
        self.handle.drive_model(model)
    }

    /// The element label, or the Java element name when the label is empty.
    pub fn display_label(&self) -> String {
        if self.label.trim().is_empty() {
            self.kind.element_name().to_string()
        } else {
            self.label.clone()
        }
    }
}

thread_local! {
    static PERIPHERAL_COLLECTOR: RefCell<Option<Vec<PeripheralInstance>>> = const { RefCell::new(None) };
}

/// Runs `f` while collecting every peripheral instantiated by
/// [`instantiate_peripheral`] on the current thread.  The GUI uses this to
/// wrap model construction and obtain the runtime handles of all peripherals
/// in the circuit.
pub fn collect_peripherals<R>(f: impl FnOnce() -> R) -> (R, Vec<PeripheralInstance>) {
    struct Restore(Option<Vec<PeripheralInstance>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let previous = self.0.take();
            PERIPHERAL_COLLECTOR.with(|cell| {
                *cell.borrow_mut() = previous;
            });
        }
    }
    let previous = PERIPHERAL_COLLECTOR.with(|cell| cell.borrow_mut().replace(Vec::new()));
    let _restore = Restore(previous);
    let result = f();
    let collected = PERIPHERAL_COLLECTOR
        .with(|cell| cell.borrow_mut().take())
        .unwrap_or_default();
    (result, collected)
}

fn record_peripheral(kind: PeripheralKind, label: &str, handle: PeripheralHandle) {
    PERIPHERAL_COLLECTOR.with(|cell| {
        if let Some(list) = cell.borrow_mut().as_mut() {
            list.push(PeripheralInstance {
                kind,
                label: label.to_string(),
                handle,
            });
        }
    });
}

// ---------------------------------------------------------------------------
// Element instantiation
// ---------------------------------------------------------------------------

fn attr_color(a: &Attrs, key: &str, default: Rgb) -> Rgb {
    let Some(value) = a.get(key) else {
        return default;
    };
    let mut rgb = default;
    for child in value.children() {
        let Ok(component) = child.as_text().trim().parse::<u8>() else {
            continue;
        };
        match child.tag() {
            Some("red") => rgb.r = component,
            Some("green") => rgb.g = component,
            Some("blue") => rgb.b = component,
            _ => {}
        }
    }
    rgb
}

fn need_inputs(inputs: &[SignalId], count: usize) -> CoreResult<()> {
    if inputs.len() < count {
        return Err(CoreError::new(format!(
            "peripheral needs {count} inputs, found {}",
            inputs.len()
        )));
    }
    Ok(())
}

fn need_outputs(outputs: &[SignalId], count: usize) -> CoreResult<()> {
    if outputs.len() < count {
        return Err(CoreError::new(format!(
            "peripheral needs {count} outputs, found {}",
            outputs.len()
        )));
    }
    Ok(())
}

/// Instantiates a peripheral element into `model` using the pin order of the
/// Java element descriptions.  Returns `None` if `el` is not a peripheral
/// handled by this module.
///
/// This is the integration point for `builder::instantiate`; keeping it here
/// allows the peripheral implementations to be tested independently of the
/// builder.
pub fn instantiate_peripheral(
    el: &DigElement,
    inputs: &[SignalId],
    outputs: &[SignalId],
    model: &mut Model,
) -> Option<CoreResult<()>> {
    let a = &el.attributes;
    let label = a.label();
    let result = match el.element_name.as_str() {
        "Terminal" => (|| {
            need_inputs(inputs, 3)?;
            let width = a.int_or("termWidth", 50).max(1) as usize;
            let height = a.int_or("termHeight", 25).max(1) as usize;
            let (node, handle) =
                TerminalNode::screen(inputs[0], inputs[1], inputs[2], width, height);
            model.add_node(&[inputs[1], inputs[2]], Box::new(node));
            record_peripheral(
                PeripheralKind::Terminal,
                &label,
                PeripheralHandle::Terminal(handle),
            );
            Ok(())
        })(),
        "Keyboard" => (|| {
            need_inputs(inputs, 2)?;
            need_outputs(outputs, 2)?;
            let (node, handle) =
                KeyboardNode::new(inputs[0], inputs[1], None, outputs[0], outputs[1]);
            model.add_node(&[inputs[0], inputs[1]], Box::new(node));
            record_peripheral(
                PeripheralKind::Keyboard,
                &label,
                PeripheralHandle::Keyboard(handle),
            );
            Ok(())
        })(),
        "VGA" => (|| {
            need_inputs(inputs, 6)?;
            let r_bits = model.signals[inputs[0]].bits;
            let (node, handle) = VgaNode::new(
                inputs[0], inputs[1], inputs[2], inputs[3], inputs[4], inputs[5], r_bits,
            );
            model.add_node(&[inputs[5]], Box::new(node));
            record_peripheral(PeripheralKind::Vga, &label, PeripheralHandle::Vga(handle));
            Ok(())
        })(),
        "GraphicCard" => (|| {
            need_inputs(inputs, 6)?;
            need_outputs(outputs, 1)?;
            let width = a.int_or("graphicWidth", 160).max(1) as usize;
            let height = a.int_or("graphicHeight", 100).max(1) as usize;
            let bits = a.int_or("Bits", 1).clamp(1, 64) as u32;
            let (node, handle) = GraphicCardNode::new(
                inputs[0], inputs[1], inputs[2], inputs[3], inputs[4], inputs[5], outputs[0],
                width, height, bits,
            );
            let node = node.with_label(a.label());
            model.add_node(&inputs[0..6], Box::new(node));
            record_peripheral(
                PeripheralKind::GraphicCard,
                &label,
                PeripheralHandle::GraphicCard(handle),
            );
            Ok(())
        })(),
        "LedMatrix" => (|| {
            need_inputs(inputs, 2)?;
            let row_bits = a.int_or("rowDataBits", 8).clamp(1, 64) as u32;
            let col_bits = a.int_or("colAddrBits", 3).clamp(1, 16) as u32;
            let color = attr_color(a, "Color", Rgb::RED);
            let persist = a.bool_or("ledPersistence", false);
            let (node, handle) =
                LedMatrixNode::new(inputs[0], inputs[1], row_bits, col_bits, color, persist);
            model.add_node(&[inputs[0], inputs[1]], Box::new(node));
            record_peripheral(
                PeripheralKind::LedMatrix,
                &label,
                PeripheralHandle::LedMatrix(handle),
            );
            Ok(())
        })(),
        "Telnet" => (|| {
            need_inputs(inputs, 4)?;
            need_outputs(outputs, 2)?;
            let port = a
                .int_or("port", i64::from(TELNET_DEFAULT_PORT))
                .clamp(1, 65535) as u16;
            let escape = a.bool_or("telnetEscape", true);
            match TelnetNode::bind(
                port, inputs[0], inputs[1], inputs[2], inputs[3], outputs[0], outputs[1],
            ) {
                Ok((node, server)) => {
                    server.set_telnet_escape(escape);
                    model.add_node(&[inputs[1], inputs[3]], Box::new(node));
                    record_peripheral(
                        PeripheralKind::Telnet,
                        &label,
                        PeripheralHandle::Telnet(server),
                    );
                    Ok(())
                }
                Err(e) => Err(CoreError::new(format!("Could not create server: {e}"))),
            }
        })(),
        "MIDI" => (|| {
            let channel = a.int_or("midiChannel", 1).clamp(1, 16) as u8;
            let instrument = a.string("midiInstrument");
            let prog_change = a.bool_or("midiProgChange", false);
            let config = MidiConfig::new(channel, instrument, prog_change)
                .map_err(|e| CoreError::new(e.to_string()))?;
            let (note, volume, on_off, pc, en, clock) = if prog_change {
                need_inputs(inputs, 6)?;
                (
                    inputs[0],
                    inputs[1],
                    inputs[2],
                    Some(inputs[3]),
                    inputs[4],
                    inputs[5],
                )
            } else {
                need_inputs(inputs, 5)?;
                (inputs[0], inputs[1], inputs[2], None, inputs[3], inputs[4])
            };
            let (node, handle) =
                MidiNode::system_with_handle(config, note, volume, on_off, pc, en, clock)
                    .map_err(|e| CoreError::new(e.to_string()))?;
            model.add_node(&[clock], Box::new(node));
            record_peripheral(PeripheralKind::Midi, &label, PeripheralHandle::Midi(handle));
            Ok(())
        })(),
        "RotEncoder" => (|| {
            need_outputs(outputs, 2)?;
            let (node, handle) = RotEncoderNode::new(outputs[0], outputs[1], None);
            model.add_node(&[], Box::new(node));
            record_peripheral(
                PeripheralKind::RotEncoder,
                &label,
                PeripheralHandle::RotEncoder(handle),
            );
            Ok(())
        })(),
        "StepperMotorUnipolar" => (|| {
            need_inputs(inputs, 5)?;
            need_outputs(outputs, 2)?;
            let invert = a.bool_or("invertOutput", true);
            let (node, handle) = StepperMotorUnipolarNode::new(
                inputs[0], inputs[1], inputs[2], inputs[3], inputs[4], outputs[0], outputs[1],
                invert,
            );
            model.add_node(&inputs[0..5], Box::new(node));
            record_peripheral(
                PeripheralKind::StepperMotorUnipolar,
                &label,
                PeripheralHandle::StepperMotorUnipolar(handle),
            );
            Ok(())
        })(),
        "StepperMotorBipolar" => (|| {
            need_inputs(inputs, 4)?;
            need_outputs(outputs, 2)?;
            let invert = a.bool_or("invertOutput", true);
            let (node, handle) = StepperMotorBipolarNode::new(
                inputs[0], inputs[1], inputs[2], inputs[3], outputs[0], outputs[1], invert,
            );
            model.add_node(&inputs[0..4], Box::new(node));
            record_peripheral(
                PeripheralKind::StepperMotorBipolar,
                &label,
                PeripheralHandle::StepperMotorBipolar(handle),
            );
            Ok(())
        })(),
        _ => return None,
    };
    Some(result)
}
