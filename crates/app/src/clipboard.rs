//! System clipboard bridge for schematic fragments and plain text.
//!
//! On Windows this uses the Win32 clipboard (`CF_UNICODETEXT`) through
//! `user32`/`kernel32`; on other platforms (and whenever the system clipboard
//! is unavailable) it falls back to an in-process memory slot.

use std::sync::Mutex;

use crate::document::ClipboardFragment;

static MEMORY: Mutex<Option<String>> = Mutex::new(None);

fn memory_copy(text: &str) {
    if let Ok(mut slot) = MEMORY.lock() {
        *slot = Some(text.to_string());
    }
}

fn memory_paste() -> Option<String> {
    MEMORY.lock().ok().and_then(|slot| slot.clone())
}

/// Copies `text` into the in-process fallback slot (never touches the OS
/// clipboard).
pub fn copy_text_memory(text: &str) {
    memory_copy(text);
}

/// Reads the in-process fallback slot.
pub fn paste_text_memory() -> Option<String> {
    memory_paste()
}

/// Clears the in-process fallback slot.
pub fn clear_memory() {
    if let Ok(mut slot) = MEMORY.lock() {
        *slot = None;
    }
}

/// Copies plain text to the system clipboard (Windows) or the in-process
/// fallback (other platforms). Always stores the text in the fallback slot so
/// a later paste can recover if the OS clipboard is unavailable. Returns
/// `true` when the system clipboard write succeeded (or on non-Windows where
/// the memory slot is the primary clipboard).
pub fn copy_text(text: &str) -> bool {
    memory_copy(text);
    #[cfg(windows)]
    {
        win::copy_text(text)
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// Reads plain text from the system clipboard (Windows), falling back to the
/// in-process slot when the OS clipboard is empty or unavailable.
pub fn paste_text() -> Option<String> {
    #[cfg(windows)]
    {
        if let Some(text) = win::paste_text() {
            return Some(text);
        }
    }
    memory_paste()
}

/// Serializes `fragment` as `.dig` XML and copies it to the clipboard.
pub fn copy_fragment(fragment: &ClipboardFragment) -> bool {
    copy_text(&fragment.to_xml())
}

/// Reads `.dig` XML from the clipboard and parses it as a fragment. Returns
/// `None` when the clipboard is empty or does not contain a valid circuit
/// fragment.
pub fn paste_fragment() -> Option<ClipboardFragment> {
    let text = paste_text()?;
    ClipboardFragment::from_xml(&text).ok()
}

/// Copies a fragment into the in-process fallback slot only.
pub fn copy_fragment_memory(fragment: &ClipboardFragment) {
    copy_text_memory(&fragment.to_xml());
}

/// Parses a fragment from the in-process fallback slot only.
pub fn paste_fragment_memory() -> Option<ClipboardFragment> {
    let text = paste_text_memory()?;
    ClipboardFragment::from_xml(&text).ok()
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::Mutex;

    type Bool = i32;
    type Handle = *mut c_void;
    type Hglobal = *mut c_void;
    type Uint = u32;
    type SizeT = usize;

    const CF_UNICODETEXT: Uint = 13;
    const GMEM_MOVEABLE: Uint = 0x0002;
    const GMEM_ZEROINIT: Uint = 0x0040;
    const MAX_CLIPBOARD_CHARS: usize = 64 * 1024 * 1024;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(hwnd: *mut c_void) -> Bool;
        fn EmptyClipboard() -> Bool;
        fn SetClipboardData(format: Uint, mem: Handle) -> Handle;
        fn GetClipboardData(format: Uint) -> Handle;
        fn CloseClipboard() -> Bool;
        fn IsClipboardFormatAvailable(format: Uint) -> Bool;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalAlloc(flags: Uint, bytes: SizeT) -> Hglobal;
        fn GlobalLock(mem: Hglobal) -> *mut c_void;
        fn GlobalUnlock(mem: Hglobal) -> Bool;
        fn GlobalFree(mem: Hglobal) -> Hglobal;
    }

    static OS_LOCK: Mutex<()> = Mutex::new(());

    fn open_clipboard() -> bool {
        for attempt in 0..4 {
            if unsafe { OpenClipboard(ptr::null_mut()) } != 0 {
                return true;
            }
            if attempt < 3 {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        false
    }

    pub fn copy_text(text: &str) -> bool {
        let _guard = OS_LOCK.lock().ok();
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = wide.len() * std::mem::size_of::<u16>();
        if !open_clipboard() {
            return false;
        }
        let mut ok = false;
        unsafe {
            if EmptyClipboard() != 0 {
                let hglobal = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes);
                if !hglobal.is_null() {
                    let locked = GlobalLock(hglobal);
                    if !locked.is_null() {
                        ptr::copy_nonoverlapping(
                            wide.as_ptr() as *const u8,
                            locked as *mut u8,
                            bytes,
                        );
                        let _ = GlobalUnlock(hglobal);
                        if !SetClipboardData(CF_UNICODETEXT, hglobal).is_null() {
                            ok = true;
                        } else {
                            let _ = GlobalFree(hglobal);
                        }
                    } else {
                        let _ = GlobalFree(hglobal);
                    }
                }
            }
            let _ = CloseClipboard();
        }
        ok
    }

    pub fn paste_text() -> Option<String> {
        let _guard = OS_LOCK.lock().ok();
        unsafe {
            if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 {
                return None;
            }
            if !open_clipboard() {
                return None;
            }
            let handle = GetClipboardData(CF_UNICODETEXT);
            if handle.is_null() {
                let _ = CloseClipboard();
                return None;
            }
            let locked = GlobalLock(handle);
            if locked.is_null() {
                let _ = CloseClipboard();
                return None;
            }
            let ptr = locked as *const u16;
            let mut len = 0usize;
            while len < MAX_CLIPBOARD_CHARS && *ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let text = String::from_utf16_lossy(slice);
            let _ = GlobalUnlock(handle);
            let _ = CloseClipboard();
            if text.is_empty() { None } else { Some(text) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::SchematicDocument;

    fn sample_fragment() -> ClipboardFragment {
        let mut doc = SchematicDocument::new_empty();
        doc.add_element(
            "And",
            (100, 100),
            &[(
                "Label".to_string(),
                digital_core::attrs::AttrValue::text("G1"),
            )],
        );
        doc.add_wire((100, 100), (140, 100));
        doc.copy_selection(&[0])
    }

    #[test]
    fn memory_text_roundtrip() {
        clear_memory();
        assert_eq!(paste_text_memory(), None);
        copy_text_memory("hello 电路");
        assert_eq!(paste_text_memory().as_deref(), Some("hello 电路"));
        clear_memory();
        assert_eq!(paste_text_memory(), None);
    }

    #[test]
    fn memory_fragment_xml_roundtrip() {
        clear_memory();
        let frag = sample_fragment();
        assert_eq!(frag.elements.len(), 1);
        copy_fragment_memory(&frag);
        let back = paste_fragment_memory().unwrap();
        assert_eq!(back.elements.len(), frag.elements.len());
        assert_eq!(back.elements[0].element_name, "And");
        assert_eq!(back.elements[0].attributes.label(), "G1");
        assert_eq!(back.wires.len(), frag.wires.len());
        clear_memory();
    }

    #[test]
    fn invalid_xml_is_rejected() {
        clear_memory();
        copy_text_memory("not a circuit");
        assert!(paste_fragment_memory().is_none());
        clear_memory();
    }
}
