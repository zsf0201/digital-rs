//! Platform MIDI backend (PERIPH-06).
//!
//! On Windows the backend talks to the system MIDI output through `winmm`
//! (`midiOutOpen` / `midiOutShortMsg` / `midiOutClose`).  When no output
//! device is present (or opening fails) the caller falls back to
//! [`crate::peripherals::NullMidiBackend`] so circuits containing a `MIDI`
//! component keep simulating on machines without MIDI hardware.

use std::sync::{Arc, Mutex, MutexGuard};

use crate::peripherals::{MidiBackend, MidiError, MidiEvent, MidiEventLog};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Serializes every `winmm` call in this process.  The Windows MIDI mapper
/// (`wdmaud.drv`) is not safe when one thread opens a device while another
/// closes it, so open/close/send all take this process-wide lock.
#[cfg(windows)]
fn winmm_guard() -> MutexGuard<'static, ()> {
    static WINMM_LOCK: Mutex<()> = Mutex::new(());
    lock(&WINMM_LOCK)
}

/// Description of the selected MIDI backend, shown in the peripheral window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MidiBackendInfo {
    /// Backend identifier: `"winmm"` or `"null"`.
    pub backend: String,
    /// Output device name when a real device was opened.
    pub device: Option<String>,
    /// Whether events are sent to a real device.
    pub available: bool,
    /// Why the real backend could not be used (fallback reason).
    pub reason: Option<String>,
}

impl MidiBackendInfo {
    pub fn null(reason: impl Into<String>) -> Self {
        Self {
            backend: "null".to_string(),
            device: None,
            available: false,
            reason: Some(reason.into()),
        }
    }
}

/// Packs a short MIDI message into the `DWORD` layout used by `midiOutShortMsg`
/// (`status | data1 << 8 | data2 << 16`).
pub fn short_message(status: u8, data1: u8, data2: u8) -> u32 {
    u32::from(status) | (u32::from(data1) << 8) | (u32::from(data2) << 16)
}

/// Note-on message for a 0-based channel.
pub fn note_on_message(channel: u8, note: u8, velocity: u8) -> u32 {
    short_message(0x90 | (channel & 0x0F), note & 0x7F, velocity & 0x7F)
}

/// Note-off message for a 0-based channel.
pub fn note_off_message(channel: u8, note: u8) -> u32 {
    short_message(0x80 | (channel & 0x0F), note & 0x7F, 0)
}

/// Program-change message for a 0-based channel.
pub fn program_change_message(channel: u8, program: u8) -> u32 {
    short_message(0xC0 | (channel & 0x0F), program & 0x7F, 0)
}

#[cfg(windows)]
mod winmm {
    use std::ffi::c_void;

    pub const MMSYSERR_NOERROR: u32 = 0;
    pub const CALLBACK_NULL: usize = 0;

    #[repr(C)]
    #[derive(Default)]
    pub struct MidiOutCapsW {
        pub w_mid: u16,
        pub w_pid: u16,
        pub v_driver_version: u32,
        pub sz_pname: [u16; 32],
        pub w_technology: u16,
        pub w_voices: u16,
        pub w_notes: u16,
        pub w_channel_mask: u16,
        pub dw_support: u32,
    }

    #[link(name = "winmm")]
    unsafe extern "system" {
        pub fn midiOutGetNumDevs() -> u32;
        pub fn midiOutOpen(
            phmo: *mut isize,
            device_id: u32,
            callback: usize,
            instance: *mut c_void,
            flags: u32,
        ) -> u32;
        pub fn midiOutShortMsg(hmo: isize, msg: u32) -> u32;
        pub fn midiOutClose(hmo: isize) -> u32;
        pub fn midiOutGetDevCapsW(device_id: usize, caps: *mut MidiOutCapsW, size: u32) -> u32;
    }
}

/// Real Windows MIDI output backend backed by `winmm`.
pub struct WinMidiBackend {
    handle: isize,
    device: String,
    log: MidiEventLog,
}

impl WinMidiBackend {
    /// Opens the given 0-based MIDI output device.
    #[cfg(windows)]
    pub fn open(device_id: u32) -> Result<Self, MidiError> {
        use winmm::*;
        let _winmm = winmm_guard();
        let count = unsafe { midiOutGetNumDevs() };
        if count == 0 {
            return Err(MidiError::Unavailable(
                "no MIDI output device available".to_string(),
            ));
        }
        if device_id >= count {
            return Err(MidiError::Unavailable(format!(
                "MIDI output device {device_id} not found (have {count})"
            )));
        }
        let mut handle: isize = 0;
        let rc = unsafe {
            midiOutOpen(
                &mut handle,
                device_id,
                CALLBACK_NULL,
                std::ptr::null_mut(),
                0,
            )
        };
        if rc != MMSYSERR_NOERROR {
            return Err(MidiError::Unavailable(format!(
                "midiOutOpen failed with error {rc}"
            )));
        }
        let device =
            device_name_locked(device_id).unwrap_or_else(|| format!("MIDI Out {device_id}"));
        Ok(Self {
            handle,
            device,
            log: Arc::new(Mutex::new(Vec::new())),
        })
    }

    #[cfg(not(windows))]
    pub fn open(_device_id: u32) -> Result<Self, MidiError> {
        Err(MidiError::Unavailable(
            "platform MIDI backend is only implemented on Windows".to_string(),
        ))
    }

    pub fn device_name(&self) -> &str {
        &self.device
    }

    pub fn log(&self) -> MidiEventLog {
        self.log.clone()
    }

    pub fn events(&self) -> Vec<MidiEvent> {
        lock(&self.log).clone()
    }

    fn send(&self, msg: u32) {
        #[cfg(windows)]
        {
            let _winmm = winmm_guard();
            unsafe {
                let _ = winmm::midiOutShortMsg(self.handle, msg);
            }
        }
        #[cfg(not(windows))]
        let _ = msg;
    }
}

/// Reads the display name of a MIDI output device (`None` when unavailable).
#[cfg(windows)]
pub fn device_name(device_id: u32) -> Option<String> {
    let _winmm = winmm_guard();
    device_name_locked(device_id)
}

#[cfg(windows)]
fn device_name_locked(device_id: u32) -> Option<String> {
    use winmm::*;
    let mut caps = MidiOutCapsW::default();
    let rc = unsafe {
        midiOutGetDevCapsW(
            device_id as usize,
            &mut caps,
            std::mem::size_of::<MidiOutCapsW>() as u32,
        )
    };
    if rc != MMSYSERR_NOERROR {
        return None;
    }
    let len = caps
        .sz_pname
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(caps.sz_pname.len());
    let name = String::from_utf16_lossy(&caps.sz_pname[..len]);
    let name = name.trim().to_string();
    if name.is_empty() { None } else { Some(name) }
}

/// Number of MIDI output devices reported by the platform.
pub fn output_device_count() -> u32 {
    #[cfg(windows)]
    {
        let _winmm = winmm_guard();
        unsafe { winmm::midiOutGetNumDevs() }
    }
    #[cfg(not(windows))]
    0
}

impl MidiBackend for WinMidiBackend {
    fn is_available(&self) -> bool {
        true
    }

    fn note_on(&mut self, channel: u8, note: u8, velocity: u8) {
        self.send(note_on_message(channel, note, velocity));
        lock(&self.log).push(MidiEvent::NoteOn {
            channel: channel + 1,
            note: note & 0x7F,
            velocity: velocity & 0x7F,
        });
    }

    fn note_off(&mut self, channel: u8, note: u8) {
        self.send(note_off_message(channel, note));
        lock(&self.log).push(MidiEvent::NoteOff {
            channel: channel + 1,
            note: note & 0x7F,
        });
    }

    fn program_change(&mut self, channel: u8, program: u8) {
        self.send(program_change_message(channel, program));
        lock(&self.log).push(MidiEvent::ProgramChange {
            channel: channel + 1,
            program: program & 0x7F,
        });
    }
}

impl Drop for WinMidiBackend {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            let _winmm = winmm_guard();
            unsafe {
                let _ = winmm::midiOutClose(self.handle);
            }
        }
    }
}

/// Opens the default platform MIDI backend, falling back to a silent
/// [`crate::peripherals::NullMidiBackend`] when no device is usable.
pub fn default_midi_backend() -> (Box<dyn MidiBackend>, MidiBackendInfo) {
    #[cfg(windows)]
    {
        match WinMidiBackend::open(0) {
            Ok(backend) => {
                let info = MidiBackendInfo {
                    backend: "winmm".to_string(),
                    device: Some(backend.device_name().to_string()),
                    available: true,
                    reason: None,
                };
                (Box::new(backend), info)
            }
            Err(err) => {
                let null = crate::peripherals::NullMidiBackend::new();
                (Box::new(null), MidiBackendInfo::null(err.to_string()))
            }
        }
    }
    #[cfg(not(windows))]
    {
        let null = crate::peripherals::NullMidiBackend::new();
        (
            Box::new(null),
            MidiBackendInfo::null("platform MIDI backend is only implemented on Windows"),
        )
    }
}

/// Probes the platform MIDI backend without keeping a device open.
pub fn backend_info() -> MidiBackendInfo {
    #[cfg(windows)]
    {
        let count = output_device_count();
        if count == 0 {
            return MidiBackendInfo::null("no MIDI output device available");
        }
        match WinMidiBackend::open(0) {
            Ok(backend) => MidiBackendInfo {
                backend: "winmm".to_string(),
                device: Some(backend.device_name().to_string()),
                available: true,
                reason: None,
            },
            Err(err) => MidiBackendInfo::null(err.to_string()),
        }
    }
    #[cfg(not(windows))]
    {
        MidiBackendInfo::null("platform MIDI backend is only implemented on Windows")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_messages_match_midi_wire_format() {
        assert_eq!(note_on_message(0, 60, 100), 0x0064_3C90);
        assert_eq!(note_on_message(15, 127, 127), 0x007F_7F9F);
        assert_eq!(note_off_message(2, 64), 0x0000_4082);
        assert_eq!(program_change_message(9, 7), 0x0000_07C9);
    }

    #[test]
    fn messages_mask_out_of_range_data() {
        assert_eq!(note_on_message(0, 0xFF, 0xFF), 0x007F_7F90);
        assert_eq!(program_change_message(0, 0x80), 0x0000_00C0);
    }

    #[test]
    fn default_backend_reports_consistent_info() {
        let (backend, info) = default_midi_backend();
        assert_eq!(backend.is_available(), info.available);
        if info.available {
            assert_eq!(info.backend, "winmm");
            assert!(info.device.is_some());
            assert!(info.reason.is_none());
        } else {
            assert_eq!(info.backend, "null");
            assert!(info.device.is_none());
            assert!(info.reason.is_some());
        }
    }

    #[test]
    fn backend_info_matches_device_count() {
        let info = backend_info();
        if output_device_count() == 0 {
            assert!(!info.available);
            assert_eq!(info.backend, "null");
        }
    }
}
