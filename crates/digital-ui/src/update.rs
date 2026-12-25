//! Manual update checking (GUI-09 / SUP-16).
//!
//! Design goals:
//! - **Zero network on startup by default** (SUP-16 / D-02): the startup hook
//!   [`check_on_startup`] returns `None` without touching the transport unless
//!   the user explicitly opted into startup checks.
//! - **Manual check**: Help → Check for Updates… / About calls
//!   [`manual_check`] (or [`UpdateChecker::check_now`]) against this
//!   repository's GitHub Releases (`DEFAULT_RELEASES_URL`), never the original
//!   Digital server.
//! - **Readable offline errors**: connection/DNS/timeout failures become
//!   [`UpdateError::Offline`] with a user-facing message; HTTP errors keep the
//!   status code and any server-provided message.
//! - **Remembered preference**: after the first manual check the UI can call
//!   [`UpdatePreferences::remember_startup_choice`] and persist it to
//!   `update.json` in the per-user config directory (atomic write, no registry).
//!
//! The HTTP layer is abstracted behind [`HttpTransport`] so tests never need
//! the network. [`SystemTransport`] uses plain `std::net::TcpStream` for
//! `http://` URLs (also used by local-server tests) and WinHTTP for `https://`
//! on Windows.

use std::cmp::Ordering;
use std::fmt;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Update source: this repository's latest GitHub release (GUI-09).
pub const DEFAULT_RELEASES_URL: &str =
    "https://api.github.com/repos/zsf0201/digital-rs/releases/latest";
/// Version compiled into this build.
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Maximum accepted response body size (2 MiB).
const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
/// Maximum number of HTTP redirects followed.
const MAX_REDIRECTS: usize = 4;

// ---------------------------------------------------------------------------
// SemVer
// ---------------------------------------------------------------------------

/// Semantic version (major.minor.patch with optional pre-release identifiers;
/// build metadata is ignored for precedence, per SemVer 2.0.0).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Vec<String>,
}

impl Version {
    /// Parses `1.2.3`, `v1.2.3`, `1.2`, `1.2.3-rc.1`, `1.2.3+build.5`.
    pub fn parse(input: &str) -> Result<Self, UpdateError> {
        let trimmed = input.trim();
        let trimmed = trimmed
            .strip_prefix('v')
            .or_else(|| trimmed.strip_prefix('V'))
            .unwrap_or(trimmed);
        if trimmed.is_empty() {
            return Err(UpdateError::Version(format!("无效的版本号：{input:?}")));
        }
        let without_build = trimmed.split('+').next().unwrap_or(trimmed);
        let (core, pre_part) = match without_build.split_once('-') {
            Some((core, pre)) => (core, Some(pre)),
            None => (without_build, None),
        };
        let parts: Vec<&str> = core.split('.').collect();
        if parts.is_empty() || parts.len() > 3 {
            return Err(UpdateError::Version(format!("无效的版本号：{input:?}")));
        }
        let mut nums = [0u64; 3];
        for (i, part) in parts.iter().enumerate() {
            if part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()) {
                return Err(UpdateError::Version(format!("无效的版本号：{input:?}")));
            }
            nums[i] = part
                .parse::<u64>()
                .map_err(|_| UpdateError::Version(format!("版本号数值溢出：{input:?}")))?;
        }
        let mut pre = Vec::new();
        if let Some(pre_str) = pre_part {
            if pre_str.is_empty() {
                return Err(UpdateError::Version(format!("无效的预发布标识：{input:?}")));
            }
            for ident in pre_str.split('.') {
                if ident.is_empty() || !ident.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                {
                    return Err(UpdateError::Version(format!("无效的预发布标识：{input:?}")));
                }
                pre.push(ident.to_string());
            }
        }
        Ok(Version {
            major: nums[0],
            minor: nums[1],
            patch: nums[2],
            pre,
        })
    }

    pub fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if !self.pre.is_empty() {
            write!(f, "-{}", self.pre.join("."))?;
        }
        Ok(())
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| compare_prerelease(&self.pre, &other.pre))
    }
}

fn compare_prerelease(a: &[String], b: &[String]) -> Ordering {
    match (a.is_empty(), b.is_empty()) {
        (true, true) => return Ordering::Equal,
        // A release has higher precedence than any pre-release of the same core.
        (true, false) => return Ordering::Greater,
        (false, true) => return Ordering::Less,
        (false, false) => {}
    }
    for (x, y) in a.iter().zip(b.iter()) {
        let ord = match (x.parse::<u64>(), y.parse::<u64>()) {
            (Ok(nx), Ok(ny)) => nx.cmp(&ny),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            (Err(_), Err(_)) => x.cmp(y),
        };
        if ord != Ordering::Equal {
            return ord;
        }
    }
    a.len().cmp(&b.len())
}

// ---------------------------------------------------------------------------
// Release metadata
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub download_url: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag: String,
    pub version: Version,
    pub name: String,
    pub html_url: String,
    pub body: String,
    pub published_at: String,
    pub prerelease: bool,
    pub draft: bool,
    pub assets: Vec<ReleaseAsset>,
}

/// Parses a GitHub Releases API payload (`/releases/latest`).
pub fn parse_release_json(body: &str) -> Result<ReleaseInfo, UpdateError> {
    let value: Value = serde_json::from_str(body)
        .map_err(|e| UpdateError::Parse(format!("更新服务返回了无法解析的 JSON：{e}")))?;
    let Some(obj) = value.as_object() else {
        return Err(UpdateError::Parse(
            "更新服务返回的 JSON 不是对象".to_string(),
        ));
    };
    let Some(tag) = obj.get("tag_name").and_then(Value::as_str) else {
        if let Some(message) = obj.get("message").and_then(Value::as_str) {
            return Err(UpdateError::Parse(format!("更新服务返回错误：{message}")));
        }
        return Err(UpdateError::Parse("更新信息缺少 tag_name".to_string()));
    };
    let version = Version::parse(tag)?;
    let text = |key: &str| {
        obj.get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let flag = |key: &str| obj.get(key).and_then(Value::as_bool).unwrap_or(false);
    let assets = obj
        .get("assets")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let name = item.get("name")?.as_str()?.to_string();
                    let download_url = item.get("browser_download_url")?.as_str()?.to_string();
                    let size = item.get("size").and_then(Value::as_u64).unwrap_or(0);
                    Some(ReleaseAsset {
                        name,
                        download_url,
                        size,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(ReleaseInfo {
        tag: tag.to_string(),
        version,
        name: text("name"),
        html_url: text("html_url"),
        body: text("body"),
        published_at: text("published_at"),
        prerelease: flag("prerelease"),
        draft: flag("draft"),
        assets,
    })
}

// ---------------------------------------------------------------------------
// Errors and status
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateError {
    /// DNS/connect/timeout failure: the machine is offline or the server is
    /// unreachable. Always carries a readable message.
    Offline(String),
    /// The server answered with a non-success HTTP status.
    Http { status: u16, message: String },
    /// The response body could not be parsed.
    Parse(String),
    /// A version/tag string was invalid.
    Version(String),
    /// The configured update URL is malformed or unsupported.
    InvalidUrl(String),
    /// Any other transport failure.
    Network(String),
}

impl UpdateError {
    /// Chinese-first user-facing message (project UI language).
    pub fn message_zh(&self) -> String {
        match self {
            UpdateError::Offline(detail) => {
                format!("无法连接更新服务器，请检查网络连接后重试（{detail}）")
            }
            UpdateError::Http { status, message } => {
                if message.is_empty() {
                    format!("更新服务器返回错误（HTTP {status}）")
                } else {
                    format!("更新服务器返回错误（HTTP {status}）：{message}")
                }
            }
            UpdateError::Parse(detail) => format!("更新信息无法解析：{detail}"),
            UpdateError::Version(detail) => format!("版本号无效：{detail}"),
            UpdateError::InvalidUrl(detail) => format!("更新地址无效：{detail}"),
            UpdateError::Network(detail) => format!("更新检查失败：{detail}"),
        }
    }

    /// English user-facing message.
    pub fn message_en(&self) -> String {
        match self {
            UpdateError::Offline(detail) => {
                format!(
                    "Unable to reach the update server. Check your network connection and try again ({detail})."
                )
            }
            UpdateError::Http { status, message } => {
                if message.is_empty() {
                    format!("The update server returned an error (HTTP {status}).")
                } else {
                    format!("The update server returned an error (HTTP {status}): {message}")
                }
            }
            UpdateError::Parse(detail) => {
                format!("Could not parse the update information: {detail}")
            }
            UpdateError::Version(detail) => format!("Invalid version: {detail}"),
            UpdateError::InvalidUrl(detail) => format!("Invalid update URL: {detail}"),
            UpdateError::Network(detail) => format!("Update check failed: {detail}"),
        }
    }

    pub fn is_offline(&self) -> bool {
        matches!(self, UpdateError::Offline(_))
    }
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message_zh())
    }
}

impl std::error::Error for UpdateError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateStatus {
    UpToDate {
        current: Version,
        latest: Version,
    },
    Available {
        current: Version,
        latest: Version,
        release: ReleaseInfo,
    },
}

impl UpdateStatus {
    pub fn is_update_available(&self) -> bool {
        matches!(self, UpdateStatus::Available { .. })
    }

    pub fn current(&self) -> &Version {
        match self {
            UpdateStatus::UpToDate { current, .. } | UpdateStatus::Available { current, .. } => {
                current
            }
        }
    }

    pub fn latest(&self) -> &Version {
        match self {
            UpdateStatus::UpToDate { latest, .. } | UpdateStatus::Available { latest, .. } => {
                latest
            }
        }
    }

    pub fn release(&self) -> Option<&ReleaseInfo> {
        match self {
            UpdateStatus::UpToDate { .. } => None,
            UpdateStatus::Available { release, .. } => Some(release),
        }
    }
}

// ---------------------------------------------------------------------------
// Preferences (remembered "check on startup" choice)
// ---------------------------------------------------------------------------

/// Persisted update-check preferences (`update.json` in the config dir).
/// Defaults are privacy-friendly: no startup network access (SUP-16 / D-02).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdatePreferences {
    pub check_on_startup: bool,
    pub last_checked_unix: Option<u64>,
    pub skipped_version: Option<String>,
    pub startup_choice_recorded: bool,
}

impl UpdatePreferences {
    /// Remembers the user's answer to "check for updates on startup?" after a
    /// manual check. Persist with [`save_prefs`].
    pub fn remember_startup_choice(&mut self, check_on_startup: bool) {
        self.check_on_startup = check_on_startup;
        self.startup_choice_recorded = true;
    }

    pub fn mark_checked(&mut self, now_unix: u64) {
        self.last_checked_unix = Some(now_unix);
    }

    pub fn skip_version(&mut self, tag: &str) {
        self.skipped_version = Some(tag.to_string());
    }

    pub fn is_skipped(&self, version: &Version) -> bool {
        self.skipped_version
            .as_deref()
            .and_then(|tag| Version::parse(tag).ok())
            .is_some_and(|skipped| skipped == *version)
    }
}

pub fn prefs_path() -> PathBuf {
    crate::config::config_dir().join("update.json")
}

/// Loads preferences; a missing or corrupt file yields defaults.
pub fn load_prefs_from(path: &Path) -> UpdatePreferences {
    let Ok(text) = std::fs::read_to_string(path) else {
        return UpdatePreferences::default();
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    serde_json::from_str::<UpdatePreferences>(text).unwrap_or_default()
}

/// Atomically saves preferences (temp file + fsync + rename, no registry).
pub fn save_prefs_to(path: &Path, prefs: &UpdatePreferences) -> Result<(), String> {
    let mut json = serde_json::to_string_pretty(prefs).map_err(|e| e.to_string())?;
    json.push('\n');
    crate::config::write_atomic(path, json.as_bytes())
}

pub fn load_prefs() -> UpdatePreferences {
    load_prefs_from(&prefs_path())
}

pub fn save_prefs(prefs: &UpdatePreferences) -> Result<(), String> {
    save_prefs_to(&prefs_path(), prefs)
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// HTTP transport
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

/// Minimal HTTP GET abstraction so update checks are testable without network.
pub trait HttpTransport: Send + Sync {
    fn get(&self, url: &str, timeout: Duration) -> Result<HttpResponse, UpdateError>;
}

/// Production transport: `http://` via `std::net::TcpStream`, `https://` via
/// WinHTTP on Windows.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemTransport;

impl HttpTransport for SystemTransport {
    fn get(&self, url: &str, timeout: Duration) -> Result<HttpResponse, UpdateError> {
        let parsed = parse_http_url(url)?;
        if parsed.https {
            #[cfg(windows)]
            {
                winhttp::get(url, timeout)
            }
            #[cfg(not(windows))]
            {
                let _ = timeout;
                Err(UpdateError::Network(
                    "此构建仅在 Windows 上支持 HTTPS 更新检查".to_string(),
                ))
            }
        } else {
            http_get(url, timeout)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ParsedUrl {
    https: bool,
    host: String,
    port: u16,
    path: String,
}

fn parse_http_url(url: &str) -> Result<ParsedUrl, UpdateError> {
    let (https, rest) = if let Some(rest) = url.strip_prefix("https://") {
        (true, rest)
    } else if let Some(rest) = url.strip_prefix("http://") {
        (false, rest)
    } else {
        return Err(UpdateError::InvalidUrl(format!(
            "仅支持 http/https 地址：{url}"
        )));
    };
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    if authority.is_empty()
        || authority
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(UpdateError::InvalidUrl(format!("主机名无效：{url}")));
    }
    let default_port = if https { 443 } else { 80 };
    let (host, port) = if let Some(stripped) = authority.strip_prefix('[') {
        let Some(end) = stripped.find(']') else {
            return Err(UpdateError::InvalidUrl(format!("IPv6 地址无效：{url}")));
        };
        let host = stripped[..end].to_string();
        let tail = &stripped[end + 1..];
        let port = if let Some(p) = tail.strip_prefix(':') {
            p.parse::<u16>()
                .map_err(|_| UpdateError::InvalidUrl(format!("端口无效：{url}")))?
        } else if tail.is_empty() {
            default_port
        } else {
            return Err(UpdateError::InvalidUrl(format!("地址无效：{url}")));
        };
        (host, port)
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) {
            let port = p
                .parse::<u16>()
                .map_err(|_| UpdateError::InvalidUrl(format!("端口无效：{url}")))?;
            (h.to_string(), port)
        } else {
            (authority.to_string(), default_port)
        }
    } else {
        (authority.to_string(), default_port)
    };
    if host.is_empty() {
        return Err(UpdateError::InvalidUrl(format!("主机名无效：{url}")));
    }
    Ok(ParsedUrl {
        https,
        host,
        port,
        path: path.to_string(),
    })
}

fn resolve_redirect(base: &str, location: &str) -> Result<String, UpdateError> {
    let location = location.trim();
    if location.starts_with("http://") || location.starts_with("https://") {
        return Ok(location.to_string());
    }
    let parsed = parse_http_url(base)?;
    let scheme = if parsed.https { "https" } else { "http" };
    let authority = if (parsed.https && parsed.port == 443) || (!parsed.https && parsed.port == 80)
    {
        parsed.host.clone()
    } else if parsed.host.contains(':') {
        format!("[{}]:{}", parsed.host, parsed.port)
    } else {
        format!("{}:{}", parsed.host, parsed.port)
    };
    if location.starts_with('/') {
        return Ok(format!("{scheme}://{authority}{location}"));
    }
    let base_path = parsed
        .path
        .rsplit_once('/')
        .map(|(dir, _)| dir)
        .unwrap_or("");
    Ok(format!("{scheme}://{authority}{base_path}/{location}"))
}

struct RawResponse {
    status: u16,
    location: Option<String>,
    body: String,
}

fn http_get(url: &str, timeout: Duration) -> Result<HttpResponse, UpdateError> {
    let mut current = url.to_string();
    for _ in 0..=MAX_REDIRECTS {
        // A plain-HTTP endpoint may redirect to HTTPS (e.g. github.com). Hand
        // the remaining redirect chain to WinHTTP so TLS is actually used.
        if current.starts_with("https://") {
            #[cfg(windows)]
            {
                return winhttp::get(&current, timeout);
            }
            #[cfg(not(windows))]
            {
                return Err(UpdateError::Network(
                    "此构建仅在 Windows 上支持 HTTPS 更新检查".to_string(),
                ));
            }
        }
        let resp = http_get_once(&current, timeout)?;
        if matches!(resp.status, 301 | 302 | 303 | 307 | 308)
            && let Some(location) = resp.location
        {
            current = resolve_redirect(&current, &location)?;
            continue;
        }
        return Ok(HttpResponse {
            status: resp.status,
            body: resp.body,
        });
    }
    Err(UpdateError::Network("更新服务器重定向次数过多".to_string()))
}

fn http_get_once(url: &str, timeout: Duration) -> Result<RawResponse, UpdateError> {
    let parsed = parse_http_url(url)?;
    let addrs: Vec<SocketAddr> = (parsed.host.as_str(), parsed.port)
        .to_socket_addrs()
        .map_err(|e| UpdateError::Offline(format!("无法解析主机 {}：{e}", parsed.host)))?
        .collect();
    if addrs.is_empty() {
        return Err(UpdateError::Offline(format!(
            "无法解析主机 {}",
            parsed.host
        )));
    }
    let mut last_err = None;
    let mut stream = None;
    for addr in &addrs {
        match TcpStream::connect_timeout(addr, timeout) {
            Ok(s) => {
                stream = Some(s);
                break;
            }
            Err(e) => last_err = Some(e),
        }
    }
    let mut stream = stream.ok_or_else(|| {
        UpdateError::Offline(format!(
            "无法连接 {}:{}（{}）",
            parsed.host,
            parsed.port,
            last_err
                .map(|e| e.to_string())
                .unwrap_or_else(|| "未知错误".to_string())
        ))
    })?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let host_header =
        if (parsed.https && parsed.port == 443) || (!parsed.https && parsed.port == 80) {
            parsed.host.clone()
        } else if parsed.host.contains(':') {
            format!("[{}]:{}", parsed.host, parsed.port)
        } else {
            format!("{}:{}", parsed.host, parsed.port)
        };
    let request = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: Digital-RS/{}\r\nAccept: application/vnd.github+json\r\nConnection: close\r\n\r\n",
        parsed.path, host_header, CURRENT_VERSION
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|e| UpdateError::Offline(format!("发送请求失败：{e}")))?;
    let mut raw = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                raw.extend_from_slice(&buf[..n]);
                if raw.len() > MAX_BODY_BYTES + 64 * 1024 {
                    return Err(UpdateError::Parse("更新服务响应过大".to_string()));
                }
            }
            Err(e) => {
                return Err(UpdateError::Offline(format!("读取响应失败：{e}")));
            }
        }
    }
    parse_http_response(&raw)
}

fn parse_http_response(raw: &[u8]) -> Result<RawResponse, UpdateError> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| UpdateError::Parse("HTTP 响应缺少头部结束标记".to_string()))?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let body_bytes = &raw[split + 4..];
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| UpdateError::Parse(format!("无法解析 HTTP 状态行：{status_line}")))?;
    let mut location = None;
    let mut chunked = false;
    let mut content_length = None;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            let name = name.trim().to_ascii_lowercase();
            let value = value.trim();
            match name.as_str() {
                "location" => location = Some(value.to_string()),
                "transfer-encoding" => {
                    if value.to_ascii_lowercase().contains("chunked") {
                        chunked = true;
                    }
                }
                "content-length" => content_length = value.parse::<usize>().ok(),
                _ => {}
            }
        }
    }
    let body = if chunked {
        decode_chunked(body_bytes)?
    } else if let Some(len) = content_length {
        if body_bytes.len() < len {
            return Err(UpdateError::Offline(
                "更新服务器响应不完整（连接提前关闭）".to_string(),
            ));
        }
        body_bytes[..len].to_vec()
    } else {
        body_bytes.to_vec()
    };
    if body.len() > MAX_BODY_BYTES {
        return Err(UpdateError::Parse("更新服务响应过大".to_string()));
    }
    Ok(RawResponse {
        status,
        location,
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}

fn decode_chunked(mut data: &[u8]) -> Result<Vec<u8>, UpdateError> {
    let mut out = Vec::new();
    loop {
        let Some(pos) = data.windows(2).position(|w| w == b"\r\n") else {
            return Err(UpdateError::Parse("chunked 响应格式错误".to_string()));
        };
        let size_line = String::from_utf8_lossy(&data[..pos]);
        let size_hex = size_line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_hex, 16)
            .map_err(|_| UpdateError::Parse("chunked 响应长度无效".to_string()))?;
        data = &data[pos + 2..];
        if size == 0 {
            break;
        }
        if data.len() < size + 2 {
            return Err(UpdateError::Parse("chunked 响应被截断".to_string()));
        }
        out.extend_from_slice(&data[..size]);
        if out.len() > MAX_BODY_BYTES {
            return Err(UpdateError::Parse("更新服务响应过大".to_string()));
        }
        data = &data[size + 2..];
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// WinHTTP transport for https:// on Windows
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod winhttp {
    use super::{
        CURRENT_VERSION, HttpResponse, MAX_BODY_BYTES, MAX_REDIRECTS, RawResponse, UpdateError,
        parse_http_url, resolve_redirect,
    };
    use std::ffi::c_void;
    use std::time::Duration;

    type Handle = *mut c_void;
    const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
    const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
    const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
    const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
    const WINHTTP_QUERY_LOCATION: u32 = 33;

    #[link(name = "winhttp")]
    unsafe extern "system" {
        fn WinHttpOpen(
            psz_agent: *const u16,
            dw_access_type: u32,
            psz_proxy: *const u16,
            psz_proxy_bypass: *const u16,
            dw_flags: u32,
        ) -> Handle;
        fn WinHttpConnect(
            h_session: Handle,
            pswz_server_name: *const u16,
            n_server_port: u16,
            dw_reserved: u32,
        ) -> Handle;
        fn WinHttpOpenRequest(
            h_connect: Handle,
            pwsz_verb: *const u16,
            pwsz_object_name: *const u16,
            pwsz_version: *const u16,
            pwsz_referrer: *const u16,
            ppwsz_accept_types: *const *const u16,
            dw_flags: u32,
        ) -> Handle;
        fn WinHttpSendRequest(
            h_request: Handle,
            lpsz_headers: *const u16,
            dw_headers_length: u32,
            lp_optional: *const c_void,
            dw_optional_length: u32,
            dw_total_length: u32,
            dw_context: usize,
        ) -> i32;
        fn WinHttpReceiveResponse(h_request: Handle, lp_reserved: *mut c_void) -> i32;
        fn WinHttpQueryHeaders(
            h_request: Handle,
            dw_info_level: u32,
            pwsz_name: *const u16,
            lp_buffer: *mut c_void,
            lpdw_buffer_length: *mut u32,
            lpdw_index: *mut u32,
        ) -> i32;
        fn WinHttpQueryDataAvailable(
            h_request: Handle,
            lpdw_number_of_bytes_available: *mut u32,
        ) -> i32;
        fn WinHttpReadData(
            h_request: Handle,
            lp_buffer: *mut c_void,
            dw_number_of_bytes_to_read: u32,
            lpdw_number_of_bytes_read: *mut u32,
        ) -> i32;
        fn WinHttpSetTimeouts(
            h_internet: Handle,
            n_resolve_timeout: i32,
            n_connect_timeout: i32,
            n_send_timeout: i32,
            n_receive_timeout: i32,
        ) -> i32;
        fn WinHttpCloseHandle(h_internet: Handle) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLastError() -> u32;
    }

    struct HandleGuard(Handle);

    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn last_error() -> u32 {
        unsafe { GetLastError() }
    }

    fn map_error(code: u32) -> UpdateError {
        match code {
            12002 | 12007 | 12029 | 12030 | 12031 | 12006 => {
                UpdateError::Offline(format!("WinHTTP 网络错误 {code}（无法连接或超时）"))
            }
            12175 => UpdateError::Network(format!("TLS 握手失败（WinHTTP {code}）")),
            other => UpdateError::Network(format!("WinHTTP 请求失败（错误码 {other}）")),
        }
    }

    pub fn get(url: &str, timeout: Duration) -> Result<HttpResponse, UpdateError> {
        let mut current = url.to_string();
        for _ in 0..=MAX_REDIRECTS {
            let resp = get_once(&current, timeout)?;
            if matches!(resp.status, 301 | 302 | 303 | 307 | 308)
                && let Some(location) = resp.location
            {
                current = resolve_redirect(&current, &location)?;
                continue;
            }
            return Ok(HttpResponse {
                status: resp.status,
                body: resp.body,
            });
        }
        Err(UpdateError::Network("更新服务器重定向次数过多".to_string()))
    }

    fn get_once(url: &str, timeout: Duration) -> Result<RawResponse, UpdateError> {
        let parsed = parse_http_url(url)?;
        let agent = wide(&format!("Digital-RS/{}", CURRENT_VERSION));
        let mut session = unsafe {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                std::ptr::null(),
                std::ptr::null(),
                0,
            )
        };
        if session.is_null() {
            session = unsafe {
                WinHttpOpen(
                    agent.as_ptr(),
                    WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                )
            };
        }
        if session.is_null() {
            return Err(map_error(last_error()));
        }
        let session = HandleGuard(session);
        let ms = timeout.as_millis().min(i32::MAX as u128) as i32;
        unsafe {
            WinHttpSetTimeouts(session.0, ms, ms, ms, ms);
        }

        let host = wide(&parsed.host);
        let connect = unsafe { WinHttpConnect(session.0, host.as_ptr(), parsed.port, 0) };
        if connect.is_null() {
            return Err(map_error(last_error()));
        }
        let connect = HandleGuard(connect);

        let verb = wide("GET");
        let path = wide(&parsed.path);
        let flags = if parsed.https { WINHTTP_FLAG_SECURE } else { 0 };
        let request = unsafe {
            WinHttpOpenRequest(
                connect.0,
                verb.as_ptr(),
                path.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                flags,
            )
        };
        if request.is_null() {
            return Err(map_error(last_error()));
        }
        let request = HandleGuard(request);

        let headers = wide(&format!(
            "User-Agent: Digital-RS/{}\r\nAccept: application/vnd.github+json\r\n",
            CURRENT_VERSION
        ));
        let headers_len = (headers.len() - 1) as u32;
        let ok = unsafe {
            WinHttpSendRequest(
                request.0,
                headers.as_ptr(),
                headers_len,
                std::ptr::null(),
                0,
                0,
                0,
            )
        };
        if ok == 0 {
            return Err(map_error(last_error()));
        }
        let ok = unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) };
        if ok == 0 {
            return Err(map_error(last_error()));
        }

        let mut status: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        let ok = unsafe {
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                std::ptr::null(),
                (&mut status as *mut u32).cast::<c_void>(),
                &mut status_len,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(map_error(last_error()));
        }

        let mut location = None;
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let mut buf = [0u16; 2048];
            let mut len = (buf.len() * 2) as u32;
            let ok = unsafe {
                WinHttpQueryHeaders(
                    request.0,
                    WINHTTP_QUERY_LOCATION,
                    std::ptr::null(),
                    buf.as_mut_ptr().cast::<c_void>(),
                    &mut len,
                    std::ptr::null_mut(),
                )
            };
            if ok != 0 {
                let units = (len as usize / 2).min(buf.len());
                let end = buf[..units].iter().position(|&c| c == 0).unwrap_or(units);
                location = Some(String::from_utf16_lossy(&buf[..end]));
            }
        }

        let mut body = Vec::new();
        loop {
            let mut available: u32 = 0;
            let ok = unsafe { WinHttpQueryDataAvailable(request.0, &mut available) };
            if ok == 0 {
                return Err(map_error(last_error()));
            }
            if available == 0 {
                break;
            }
            let chunk = available.min(64 * 1024) as usize;
            let mut buf = vec![0u8; chunk];
            let mut read: u32 = 0;
            let ok = unsafe {
                WinHttpReadData(
                    request.0,
                    buf.as_mut_ptr().cast::<c_void>(),
                    chunk as u32,
                    &mut read,
                )
            };
            if ok == 0 {
                return Err(map_error(last_error()));
            }
            if read == 0 {
                break;
            }
            body.extend_from_slice(&buf[..read as usize]);
            if body.len() > MAX_BODY_BYTES {
                return Err(UpdateError::Parse("更新服务响应过大".to_string()));
            }
        }

        Ok(RawResponse {
            status: status as u16,
            location,
            body: String::from_utf8_lossy(&body).into_owned(),
        })
    }
}

// ---------------------------------------------------------------------------
// Checker
// ---------------------------------------------------------------------------

/// Performs manual update checks against a configurable release URL.
pub struct UpdateChecker<T: HttpTransport> {
    transport: T,
    current: Version,
    releases_url: String,
    timeout: Duration,
}

impl<T: HttpTransport> UpdateChecker<T> {
    pub fn new(transport: T) -> Self {
        UpdateChecker {
            transport,
            current: Version::parse(CURRENT_VERSION).expect("CARGO_PKG_VERSION must be SemVer"),
            releases_url: DEFAULT_RELEASES_URL.to_string(),
            timeout: Duration::from_secs(8),
        }
    }

    pub fn with_current_version(mut self, version: Version) -> Self {
        self.current = version;
        self
    }

    pub fn with_releases_url(mut self, url: impl Into<String>) -> Self {
        self.releases_url = url.into();
        self
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn current_version(&self) -> &Version {
        &self.current
    }

    pub fn releases_url(&self) -> &str {
        &self.releases_url
    }

    /// Evaluates a parsed release against the current version.
    pub fn evaluate(&self, release: ReleaseInfo) -> UpdateStatus {
        if release.version > self.current {
            UpdateStatus::Available {
                current: self.current.clone(),
                latest: release.version.clone(),
                release,
            }
        } else {
            UpdateStatus::UpToDate {
                current: self.current.clone(),
                latest: release.version,
            }
        }
    }

    /// Performs the network request and returns whether an update is available.
    pub fn check_now(&self) -> Result<UpdateStatus, UpdateError> {
        let response = self.transport.get(&self.releases_url, self.timeout)?;
        if response.status == 404 {
            return Err(UpdateError::Http {
                status: 404,
                message: "尚未发布任何版本".to_string(),
            });
        }
        if !(200..300).contains(&response.status) {
            let message = serde_json::from_str::<Value>(&response.body)
                .ok()
                .and_then(|v| {
                    v.get("message")
                        .and_then(Value::as_str)
                        .map(|s| s.to_string())
                })
                .unwrap_or_default();
            return Err(UpdateError::Http {
                status: response.status,
                message,
            });
        }
        let release = parse_release_json(&response.body)?;
        Ok(self.evaluate(release))
    }
}

/// Startup hook: performs **zero network requests** unless the user opted into
/// startup checks. Returns `None` when no check was attempted.
pub fn check_on_startup<T: HttpTransport>(
    checker: &UpdateChecker<T>,
    prefs: &mut UpdatePreferences,
) -> Option<Result<UpdateStatus, UpdateError>> {
    if !prefs.check_on_startup {
        return None;
    }
    let result = checker.check_now();
    prefs.mark_checked(now_unix());
    Some(result)
}

/// Manual check (Help → Check for Updates…): always performs one request and
/// records the attempt time in `prefs`.
pub fn manual_check<T: HttpTransport>(
    checker: &UpdateChecker<T>,
    prefs: &mut UpdatePreferences,
) -> Result<UpdateStatus, UpdateError> {
    let result = checker.check_now();
    prefs.mark_checked(now_unix());
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    #[derive(Clone)]
    struct MockTransport {
        response: Result<HttpResponse, UpdateError>,
        calls: Arc<AtomicUsize>,
        last_url: Arc<Mutex<Option<String>>>,
    }

    impl MockTransport {
        fn ok(status: u16, body: &str) -> Self {
            MockTransport {
                response: Ok(HttpResponse {
                    status,
                    body: body.to_string(),
                }),
                calls: Arc::new(AtomicUsize::new(0)),
                last_url: Arc::new(Mutex::new(None)),
            }
        }

        fn err(err: UpdateError) -> Self {
            MockTransport {
                response: Err(err),
                calls: Arc::new(AtomicUsize::new(0)),
                last_url: Arc::new(Mutex::new(None)),
            }
        }

        fn calls(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }
    }

    impl HttpTransport for MockTransport {
        fn get(&self, url: &str, _timeout: Duration) -> Result<HttpResponse, UpdateError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            *self.last_url.lock().unwrap() = Some(url.to_string());
            self.response.clone()
        }
    }

    fn release_json(tag: &str) -> String {
        format!(
            r#"{{
                "tag_name": "{tag}",
                "name": "Digital RS {tag}",
                "html_url": "https://github.com/zsf0201/digital-rs/releases/tag/{tag}",
                "body": "Release notes",
                "published_at": "2026-12-24T00:00:00Z",
                "prerelease": false,
                "draft": false,
                "assets": [
                    {{"name": "Digital-RS-setup.exe", "browser_download_url": "https://example.invalid/setup.exe", "size": 1234}}
                ]
            }}"#
        )
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("digital_rs_update_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn version_parse_and_ordering() {
        let v = |s: &str| Version::parse(s).unwrap();
        assert_eq!(v("0.1.0").to_string(), "0.1.0");
        assert_eq!(v("v1.2.3").to_string(), "1.2.3");
        assert_eq!(v("1.2").to_string(), "1.2.0");
        assert_eq!(v("1.2.3-rc.1+build.5").to_string(), "1.2.3-rc.1");
        assert_eq!(v("1.2.3+a"), v("1.2.3+b"));
        assert!(v("0.1.0") < v("0.2.0"));
        assert!(v("0.9.9") < v("1.0.0"));
        assert!(v("1.0.0-alpha") < v("1.0.0-alpha.1"));
        assert!(v("1.0.0-alpha.1") < v("1.0.0-beta"));
        assert!(v("1.0.0-beta") < v("1.0.0-rc.1"));
        assert!(v("1.0.0-rc.1") < v("1.0.0"));
        assert!(v("1.0.0-rc.2") < v("1.0.0-rc.10"));
        assert!(v("1.0.0-1") < v("1.0.0-alpha"));
        assert!(v("1.0.0-alpha") < v("1.0.0-alpha.beta"));
        for bad in [
            "",
            "abc",
            "1.x.0",
            "1.2.3-",
            "1.2.3-..1",
            "v",
            "1.2.3.4",
            "1.2.3-a b",
        ] {
            assert!(Version::parse(bad).is_err(), "expected error for {bad:?}");
        }
    }

    #[test]
    fn parse_release_json_github_shape() {
        let release = parse_release_json(&release_json("v0.2.0")).unwrap();
        assert_eq!(release.tag, "v0.2.0");
        assert_eq!(release.version, Version::parse("0.2.0").unwrap());
        assert_eq!(release.name, "Digital RS v0.2.0");
        assert_eq!(
            release.html_url,
            "https://github.com/zsf0201/digital-rs/releases/tag/v0.2.0"
        );
        assert_eq!(release.assets.len(), 1);
        assert_eq!(release.assets[0].name, "Digital-RS-setup.exe");
        assert_eq!(release.assets[0].size, 1234);
        assert!(!release.prerelease && !release.draft);

        let err = parse_release_json(r#"{"message":"API rate limit exceeded"}"#).unwrap_err();
        assert!(matches!(err, UpdateError::Parse(_)));
        assert!(err.to_string().contains("API rate limit exceeded"));
        assert!(parse_release_json("not json").is_err());
        assert!(parse_release_json("[]").is_err());
        assert!(parse_release_json(r#"{"tag_name":"not-a-version"}"#).is_err());
    }

    #[test]
    fn check_now_reports_available_update() {
        let transport = MockTransport::ok(200, &release_json("v0.2.0"));
        let checker = UpdateChecker::new(transport.clone())
            .with_current_version(Version::parse("0.1.0").unwrap());
        let status = checker.check_now().unwrap();
        assert!(status.is_update_available());
        assert_eq!(status.current(), &Version::parse("0.1.0").unwrap());
        assert_eq!(status.latest(), &Version::parse("0.2.0").unwrap());
        let release = status.release().unwrap();
        assert_eq!(release.tag, "v0.2.0");
        assert_eq!(transport.calls(), 1);
        assert_eq!(
            transport.last_url.lock().unwrap().as_deref(),
            Some(DEFAULT_RELEASES_URL)
        );
    }

    #[test]
    fn check_now_up_to_date_and_older_release() {
        for tag in ["v0.1.0", "v0.0.9", "0.1.0"] {
            let transport = MockTransport::ok(200, &release_json(tag));
            let checker = UpdateChecker::new(transport)
                .with_current_version(Version::parse("0.1.0").unwrap());
            let status = checker.check_now().unwrap();
            assert!(!status.is_update_available(), "tag {tag}");
            assert!(status.release().is_none());
            assert_eq!(status.latest(), &Version::parse(tag).unwrap());
        }
    }

    #[test]
    fn check_now_http_errors_are_readable() {
        let transport = MockTransport::ok(403, r#"{"message":"API rate limit exceeded"}"#);
        let checker = UpdateChecker::new(transport);
        let err = checker.check_now().unwrap_err();
        assert_eq!(
            err,
            UpdateError::Http {
                status: 403,
                message: "API rate limit exceeded".to_string()
            }
        );
        let text = err.to_string();
        assert!(text.contains("403"), "{text}");
        assert!(text.contains("API rate limit exceeded"), "{text}");
        assert!(err.message_en().contains("403"));

        let transport = MockTransport::ok(404, "{}");
        let err = UpdateChecker::new(transport).check_now().unwrap_err();
        assert!(matches!(err, UpdateError::Http { status: 404, .. }));
        assert!(err.to_string().contains("404"));
    }

    #[test]
    fn offline_error_is_readable() {
        let transport = MockTransport::err(UpdateError::Offline("连接被拒绝".to_string()));
        let checker = UpdateChecker::new(transport);
        let err = checker.check_now().unwrap_err();
        assert!(err.is_offline());
        let zh = err.to_string();
        assert!(zh.contains("无法连接更新服务器"), "{zh}");
        assert!(zh.contains("检查网络"), "{zh}");
        assert!(err.message_en().contains("network"));
    }

    #[test]
    fn startup_check_makes_zero_network_calls_by_default() {
        let transport = MockTransport::ok(200, &release_json("v0.2.0"));
        let checker = UpdateChecker::new(transport.clone())
            .with_current_version(Version::parse("0.1.0").unwrap());
        let mut prefs = UpdatePreferences::default();
        assert!(!prefs.check_on_startup);
        assert!(check_on_startup(&checker, &mut prefs).is_none());
        assert_eq!(
            transport.calls(),
            0,
            "startup must not touch the network by default"
        );
        assert!(prefs.last_checked_unix.is_none());

        // After the user opts in, the startup hook performs exactly one check.
        prefs.remember_startup_choice(true);
        let result = check_on_startup(&checker, &mut prefs).unwrap().unwrap();
        assert!(result.is_update_available());
        assert_eq!(transport.calls(), 1);
        assert!(prefs.last_checked_unix.is_some());
    }

    #[test]
    fn manual_check_records_time_and_remembers_choice() {
        let transport = MockTransport::ok(200, &release_json("v0.2.0"));
        let checker = UpdateChecker::new(transport.clone())
            .with_current_version(Version::parse("0.1.0").unwrap());
        let mut prefs = UpdatePreferences::default();
        let status = manual_check(&checker, &mut prefs).unwrap();
        assert!(status.is_update_available());
        assert_eq!(transport.calls(), 1);
        assert!(prefs.last_checked_unix.is_some());
        assert!(!prefs.startup_choice_recorded);

        prefs.remember_startup_choice(true);
        assert!(prefs.startup_choice_recorded);
        assert!(prefs.check_on_startup);
        prefs.remember_startup_choice(false);
        assert!(prefs.startup_choice_recorded);
        assert!(!prefs.check_on_startup);
    }

    #[test]
    fn prefs_roundtrip_corrupt_and_missing() {
        let dir = temp_dir("prefs");
        let path = dir.join("update.json");
        assert_eq!(load_prefs_from(&path), UpdatePreferences::default());

        let mut prefs = UpdatePreferences::default();
        prefs.remember_startup_choice(true);
        prefs.mark_checked(1_700_000_000);
        prefs.skip_version("v0.2.0");
        save_prefs_to(&path, &prefs).unwrap();
        assert_eq!(load_prefs_from(&path), prefs);
        assert!(prefs.is_skipped(&Version::parse("0.2.0").unwrap()));
        assert!(!prefs.is_skipped(&Version::parse("0.3.0").unwrap()));
        assert!(path.exists());
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp-"))
            .collect();
        assert!(leftovers.is_empty());

        std::fs::write(&path, "{ broken").unwrap();
        assert_eq!(load_prefs_from(&path), UpdatePreferences::default());
        std::fs::write(&path, r#"{"check_on_startup":true}"#).unwrap();
        let partial = load_prefs_from(&path);
        assert!(partial.check_on_startup);
        assert!(partial.last_checked_unix.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn custom_url_is_used() {
        let transport = MockTransport::ok(200, &release_json("v0.2.0"));
        let checker = UpdateChecker::new(transport.clone())
            .with_releases_url("http://127.0.0.1:9/custom/latest");
        let _ = checker.check_now();
        assert_eq!(
            transport.last_url.lock().unwrap().as_deref(),
            Some("http://127.0.0.1:9/custom/latest")
        );
    }

    #[test]
    fn url_parsing_and_redirect_resolution() {
        let p = parse_http_url("https://api.github.com/repos/a/b/releases/latest").unwrap();
        assert!(p.https);
        assert_eq!(p.host, "api.github.com");
        assert_eq!(p.port, 443);
        assert_eq!(p.path, "/repos/a/b/releases/latest");

        let p = parse_http_url("http://127.0.0.1:8080/x?y=1").unwrap();
        assert!(!p.https);
        assert_eq!(p.host, "127.0.0.1");
        assert_eq!(p.port, 8080);
        assert_eq!(p.path, "/x?y=1");

        let p = parse_http_url("http://[::1]:9000/").unwrap();
        assert_eq!(p.host, "::1");
        assert_eq!(p.port, 9000);

        assert!(parse_http_url("ftp://example.com/x").is_err());
        assert!(parse_http_url("https:///nohost").is_err());
        assert!(parse_http_url("http://bad host/x").is_err());

        assert_eq!(
            resolve_redirect("https://api.github.com/a/b", "/c/d").unwrap(),
            "https://api.github.com/c/d"
        );
        assert_eq!(
            resolve_redirect("http://127.0.0.1:8080/a/b", "http://other/x").unwrap(),
            "http://other/x"
        );
    }

    #[test]
    fn http_transport_against_local_server() {
        let _ports = crate::PORT_TEST_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let body = release_json("v0.2.0");
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            assert!(req.starts_with("GET /releases/latest HTTP/1.1"), "{req}");
            assert!(req.contains("User-Agent: Digital-RS/"), "{req}");
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream.write_all(resp.as_bytes()).unwrap();
        });
        let checker = UpdateChecker::new(SystemTransport)
            .with_current_version(Version::parse("0.1.0").unwrap())
            .with_releases_url(format!("http://{addr}/releases/latest"))
            .with_timeout(Duration::from_secs(5));
        let status = checker.check_now().unwrap();
        assert!(status.is_update_available());
        assert_eq!(status.latest(), &Version::parse("0.2.0").unwrap());
        server.join().unwrap();
    }

    #[test]
    fn http_transport_handles_chunked_and_redirect() {
        let _ports = crate::PORT_TEST_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let body = release_json("v0.3.0");
        let server = std::thread::spawn(move || {
            // First request: redirect to /final.
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf).unwrap();
            let resp = "HTTP/1.1 302 Found\r\nLocation: /final\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            stream.write_all(resp.as_bytes()).unwrap();
            drop(stream);
            // Second request: chunked response.
            let (mut stream, _) = listener.accept().unwrap();
            let n = stream.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            assert!(req.starts_with("GET /final HTTP/1.1"), "{req}");
            let mid = body.len() / 2;
            let chunked = format!(
                "{:x}\r\n{}\r\n{:x}\r\n{}\r\n0\r\n\r\n",
                mid,
                &body[..mid],
                body.len() - mid,
                &body[mid..]
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{chunked}"
            );
            stream.write_all(resp.as_bytes()).unwrap();
        });
        let checker = UpdateChecker::new(SystemTransport)
            .with_current_version(Version::parse("0.1.0").unwrap())
            .with_releases_url(format!("http://{addr}/start"))
            .with_timeout(Duration::from_secs(5));
        let status = checker.check_now().unwrap();
        assert!(status.is_update_available());
        assert_eq!(status.latest(), &Version::parse("0.3.0").unwrap());
        server.join().unwrap();
    }

    #[test]
    fn http_transport_offline_is_readable() {
        let _ports = crate::PORT_TEST_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        // Reserve a port, then drop the listener so connecting is refused.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        let checker = UpdateChecker::new(SystemTransport)
            .with_releases_url(format!("http://{addr}/latest"))
            .with_timeout(Duration::from_millis(500));
        let err = checker.check_now().unwrap_err();
        assert!(err.is_offline(), "expected offline error, got {err:?}");
        let text = err.to_string();
        assert!(text.contains("无法连接更新服务器"), "{text}");
        assert!(text.contains("检查网络"), "{text}");
    }

    #[test]
    fn invalid_urls_are_rejected_by_system_transport() {
        for url in [
            "ftp://example.com/x",
            "https:///nohost",
            "http://bad host/x",
            "file:///C:/x",
        ] {
            let err = SystemTransport
                .get(url, Duration::from_millis(200))
                .unwrap_err();
            assert!(
                matches!(err, UpdateError::InvalidUrl(_)),
                "{url}: expected InvalidUrl, got {err:?}"
            );
        }
    }

    #[test]
    fn https_transport_offline_error_is_readable() {
        #[cfg(windows)]
        {
            let checker = UpdateChecker::new(SystemTransport)
                .with_releases_url("https://127.0.0.1:1/releases/latest")
                .with_timeout(Duration::from_millis(800));
            let err = checker.check_now().unwrap_err();
            assert!(err.is_offline(), "expected offline error, got {err:?}");
            let text = err.to_string();
            assert!(text.contains("无法连接更新服务器"), "{text}");
            assert!(text.contains("检查网络"), "{text}");
            assert!(err.message_en().contains("network"));
        }
    }

    #[test]
    fn parse_http_response_edge_cases() {
        assert!(matches!(
            parse_http_response(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n"),
            Err(UpdateError::Parse(_))
        ));
        assert!(matches!(
            parse_http_response(b"garbage\r\n\r\n"),
            Err(UpdateError::Parse(_))
        ));
        assert!(matches!(
            parse_http_response(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nshort"),
            Err(UpdateError::Offline(_))
        ));
        assert!(matches!(
            parse_http_response(
                b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\nabc\r\n0\r\n\r\n"
            ),
            Err(UpdateError::Parse(_))
        ));
        assert!(matches!(
            parse_http_response(
                b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nab\r\n"
            ),
            Err(UpdateError::Parse(_))
        ));
        let mut oversized = b"HTTP/1.1 200 OK\r\nContent-Length: 2097153\r\n\r\n".to_vec();
        oversized.resize(oversized.len() + MAX_BODY_BYTES + 1, b'a');
        assert!(matches!(
            parse_http_response(&oversized),
            Err(UpdateError::Parse(_))
        ));
    }

    #[test]
    fn http_transport_rejects_truncated_response() {
        let _ports = crate::PORT_TEST_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf).unwrap();
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\nshort",
                )
                .unwrap();
        });
        let checker = UpdateChecker::new(SystemTransport)
            .with_releases_url(format!("http://{addr}/latest"))
            .with_timeout(Duration::from_secs(5));
        let err = checker.check_now().unwrap_err();
        assert!(err.is_offline(), "expected offline error, got {err:?}");
        assert!(err.to_string().contains("响应不完整"), "{err}");
        server.join().unwrap();
    }

    #[test]
    fn http_transport_redirect_loop_is_bounded() {
        let _ports = crate::PORT_TEST_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let mut accepted = 0usize;
            for _ in 0..=MAX_REDIRECTS {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                accepted += 1;
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf).unwrap();
                let resp = "HTTP/1.1 302 Found\r\nLocation: /loop\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = stream.write_all(resp.as_bytes());
            }
            accepted
        });
        let checker = UpdateChecker::new(SystemTransport)
            .with_releases_url(format!("http://{addr}/loop"))
            .with_timeout(Duration::from_secs(5));
        let err = checker.check_now().unwrap_err();
        assert!(
            matches!(&err, UpdateError::Network(msg) if msg.contains("重定向次数过多")),
            "expected redirect limit error, got {err:?}"
        );
        assert_eq!(server.join().unwrap(), MAX_REDIRECTS + 1);
    }

    #[test]
    #[ignore = "requires network access to api.github.com"]
    fn live_https_github_api_and_release_check() {
        let transport = SystemTransport;
        let resp = transport
            .get(
                "https://api.github.com/repos/zsf0201/digital-rs",
                Duration::from_secs(20),
            )
            .unwrap();
        match resp.status {
            200 => {
                assert!(
                    resp.body.contains("\"full_name\""),
                    "unexpected GitHub API body: {}",
                    &resp.body[..resp.body.len().min(200)]
                );
                assert!(resp.body.contains("zsf0201/digital-rs"));
            }
            // Unauthenticated GitHub API calls are rate limited per IP; a 403
            // with the rate-limit message still proves the HTTPS path works.
            403 => assert!(
                resp.body.contains("rate limit"),
                "unexpected 403 body: {}",
                &resp.body[..resp.body.len().min(200)]
            ),
            other => panic!("unexpected GitHub API status {other}: {}", resp.body),
        }

        let checker = UpdateChecker::new(SystemTransport).with_timeout(Duration::from_secs(20));
        match checker.check_now() {
            Ok(status) => {
                assert!(status.latest() >= &Version::parse("0.0.0").unwrap());
            }
            // The repository currently has no published release; a 404 from
            // the GitHub API is a valid HTTPS answer and must be reported as
            // an HTTP error, not as an offline/transport failure.
            Err(UpdateError::Http { status: 404, .. }) => {}
            Err(UpdateError::Http {
                status: 403,
                message,
            }) => {
                assert!(message.contains("rate limit"), "unexpected 403: {message}");
            }
            Err(other) => panic!("unexpected live update error: {other:?}"),
        }
    }

    #[test]
    #[ignore = "requires network access to github.com"]
    fn live_https_follows_http_to_https_redirect() {
        let resp = SystemTransport
            .get(
                "http://github.com/zsf0201/digital-rs",
                Duration::from_secs(20),
            )
            .unwrap();
        assert_eq!(resp.status, 200);
        assert!(resp.body.contains("digital-rs"));
    }

    #[test]
    #[ignore = "requires network access"]
    fn live_https_unresolvable_host_is_offline() {
        let err = SystemTransport
            .get(
                "https://digital-rs-nonexistent.invalid/latest",
                Duration::from_secs(5),
            )
            .unwrap_err();
        assert!(err.is_offline(), "expected offline error, got {err:?}");
        assert!(err.to_string().contains("无法连接更新服务器"));
    }
}
