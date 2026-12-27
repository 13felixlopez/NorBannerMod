//! Win32 clipboard text access and in-memory clipboard history.

use std::ptr::copy_nonoverlapping;

use windows::Win32::{
    Foundation::{GlobalFree, HANDLE, HGLOBAL},
    System::{
        DataExchange::{
            CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
        },
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
        Ole::CF_UNICODETEXT,
    },
};

/// Maximum number of Unicode scalar values accepted for a single history entry.
const MAX_ENTRY_CHARS: usize = 8192;

/// A single text entry stored in [`ClipboardHistory`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardEntry {
    pub text: String,
    pub color_hex: Option<String>,
    pub timestamp_ms: u64,
}

/// Bounded, deduplicated, most-recent-first history of copied text snippets.
#[derive(Clone, Debug, Default)]
pub struct ClipboardHistory {
    entries: Vec<ClipboardEntry>,
    max_entries: usize,
}

impl ClipboardHistory {
    /// Creates an empty history retaining at most `max_entries` items.
    #[must_use]
    pub fn new(max_entries: usize) -> Self {
        Self {
            entries: Vec::new(),
            max_entries,
        }
    }

    /// Inserts `text` at the front of the history.
    ///
    /// Ignores empty/whitespace-only strings, strings exceeding 8192 chars, or
    /// histories with `max_entries == 0`. If `text` already exists in the
    /// history, it is moved to the front with `timestamp_ms`.
    ///
    /// Returns `true` if the front entry changed.
    pub fn push(&mut self, text: String, timestamp_ms: u64) -> bool {
        if self.max_entries == 0 || text.trim().is_empty() || text.chars().count() > MAX_ENTRY_CHARS
        {
            return false;
        }

        if let Some(pos) = self.entries.iter().position(|entry| entry.text == text) {
            if pos == 0 {
                return false;
            }
            let mut existing = self.entries.remove(pos);
            existing.timestamp_ms = timestamp_ms;
            self.entries.insert(0, existing);
            return true;
        }

        let color_hex = detect_hex_color(&text);
        self.entries.insert(
            0,
            ClipboardEntry {
                text,
                color_hex,
                timestamp_ms,
            },
        );
        self.entries.truncate(self.max_entries);
        true
    }

    /// Returns stored entries ordered from most recent to oldest.
    #[must_use]
    pub fn entries(&self) -> &[ClipboardEntry] {
        &self.entries
    }

    /// Removes all entries from the history.
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Detects a CSS hex color (`#RGB` or `#RRGGBB`) in `text` after trimming
/// surrounding whitespace.
#[must_use]
pub fn detect_hex_color(text: &str) -> Option<String> {
    let trimmed = text.trim();
    let hex = trimmed.strip_prefix('#')?;
    if matches!(hex.len(), 3 | 6) && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

struct ClipboardGuard;

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        // SAFETY: `ClipboardGuard` is only constructed after a successful
        // `OpenClipboard` call on this thread and closes it exactly once.
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// Reads the current Unicode text (`CF_UNICODETEXT`) from the Windows
/// clipboard, or returns `None` if unavailable.
#[must_use]
pub fn read_text() -> Option<String> {
    // SAFETY: Opening the clipboard with `None` associates it with the current
    // task; `ClipboardGuard` guarantees `CloseClipboard` runs on every path.
    unsafe {
        OpenClipboard(None).ok()?;
    }
    let _guard = ClipboardGuard;

    // SAFETY: The clipboard is open on this thread. `GetClipboardData` returns
    // a clipboard-owned global memory handle that remains valid until
    // `CloseClipboard` is called.
    let handle = unsafe { GetClipboardData(u32::from(CF_UNICODETEXT.0)).ok()? };
    let hglobal = HGLOBAL(handle.0);

    // SAFETY: `hglobal` is a valid global memory handle owned by the clipboard.
    // We bound the UTF-16 scan by `GlobalSize` and unlock before returning.
    unsafe {
        let byte_size = GlobalSize(hglobal);
        if byte_size < size_of::<u16>() {
            return None;
        }
        let ptr = GlobalLock(hglobal);
        if ptr.is_null() {
            return None;
        }
        let max_u16 = byte_size / size_of::<u16>();
        let slice = std::slice::from_raw_parts(ptr.cast::<u16>(), max_u16);
        let len = slice.iter().position(|&unit| unit == 0).unwrap_or(max_u16);
        let text = String::from_utf16_lossy(&slice[..len]);
        let _ = GlobalUnlock(hglobal);
        Some(text)
    }
}

/// Writes `text` as null-terminated UTF-16 (`CF_UNICODETEXT`) to the Windows
/// clipboard.
///
/// Returns `true` on success.
#[must_use]
pub fn write_text(text: &str) -> bool {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = wide.len() * size_of::<u16>();

    // SAFETY: Opening the clipboard with `None` associates it with the current
    // task; `ClipboardGuard` guarantees `CloseClipboard` runs on every path.
    if unsafe { OpenClipboard(None) }.is_err() {
        return false;
    }
    let _guard = ClipboardGuard;

    // SAFETY: The clipboard is open on this thread.
    if unsafe { EmptyClipboard() }.is_err() {
        return false;
    }

    // SAFETY: Allocates a moveable global memory block large enough for `wide`.
    let Ok(hglobal) = (unsafe { GlobalAlloc(GMEM_MOVEABLE, byte_len) }) else {
        return false;
    };

    // SAFETY: `hglobal` was just allocated with `byte_len` bytes. On failure
    // before ownership transfers to `SetClipboardData`, we free `hglobal`.
    unsafe {
        let ptr = GlobalLock(hglobal);
        if ptr.is_null() {
            let _ = GlobalFree(Some(hglobal));
            return false;
        }
        copy_nonoverlapping(wide.as_ptr(), ptr.cast::<u16>(), wide.len());
        let _ = GlobalUnlock(hglobal);

        if SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(hglobal.0))).is_err() {
            let _ = GlobalFree(Some(hglobal));
            return false;
        }
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_hex_color_matches_rgb_and_rrggbb() {
        assert_eq!(detect_hex_color("#fff"), Some("#fff".to_owned()));
        assert_eq!(detect_hex_color("  #1a2B3c \n"), Some("#1a2B3c".to_owned()));
        assert_eq!(detect_hex_color("#1234"), None);
        assert_eq!(detect_hex_color("#12345g"), None);
        assert_eq!(detect_hex_color("123456"), None);
        assert_eq!(detect_hex_color(""), None);
    }

    #[test]
    fn push_ignores_empty_whitespace_and_oversized_entries() {
        let mut history = ClipboardHistory::new(5);
        assert!(!history.push(String::new(), 1));
        assert!(!history.push("   \t\n  ".to_owned(), 2));
        assert!(!history.push("a".repeat(MAX_ENTRY_CHARS + 1), 3));
        assert!(history.entries().is_empty());
        assert!(history.push("a".repeat(MAX_ENTRY_CHARS), 4));
        assert_eq!(history.entries().len(), 1);
    }

    #[test]
    fn push_deduplicates_and_moves_existing_entry_to_front() {
        let mut history = ClipboardHistory::new(5);
        assert!(history.push("first".to_owned(), 10));
        assert!(history.push("#ff00aa".to_owned(), 20));
        // Repeating the current front entry is a no-op.
        assert!(!history.push("#ff00aa".to_owned(), 25));
        // Pushing an older entry moves it to front with the new timestamp.
        assert!(history.push("first".to_owned(), 30));

        assert_eq!(history.entries().len(), 2);
        assert_eq!(history.entries()[0].text, "first");
        assert_eq!(history.entries()[0].timestamp_ms, 30);
        assert_eq!(history.entries()[0].color_hex, None);
        assert_eq!(history.entries()[1].text, "#ff00aa");
        assert_eq!(history.entries()[1].color_hex.as_deref(), Some("#ff00aa"));
    }

    #[test]
    fn push_enforces_max_capacity_and_clear_empties_history() {
        let mut history = ClipboardHistory::new(2);
        assert!(history.push("one".to_owned(), 1));
        assert!(history.push("two".to_owned(), 2));
        assert!(history.push("three".to_owned(), 3));

        assert_eq!(history.entries().len(), 2);
        assert_eq!(history.entries()[0].text, "three");
        assert_eq!(history.entries()[1].text, "two");

        history.clear();
        assert!(history.entries().is_empty());
    }
}
