//! Win32 clipboard text and image (`CF_DIB`) access, plus bounded
//! in-memory and optional on-disk clipboard history.

use std::{fs, path::Path, ptr::copy_nonoverlapping};

use serde::{Deserialize, Serialize};
use windows::Win32::{
    Foundation::{GlobalFree, HANDLE, HGLOBAL},
    System::{
        DataExchange::{
            CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
            IsClipboardFormatAvailable, OpenClipboard, SetClipboardData,
        },
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
        Ole::{CF_DIB, CF_UNICODETEXT},
    },
};

/// Maximum number of Unicode scalar values accepted for a single text entry.
const MAX_ENTRY_CHARS: usize = 8192;
/// Maximum size in bytes accepted for a single clipboard image (`CF_DIB`, 8 MiB).
const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
/// Maximum number of image entries retained in memory at once.
const MAX_IMAGE_ENTRIES: usize = 5;
/// Minimum size of a Win32 `BITMAPINFOHEADER` inside `CF_DIB`.
const BITMAP_INFO_HEADER_MIN: usize = 40;

/// Metadata and lossless `CF_DIB` payload for a copied bitmap image.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardImage {
    pub width: u32,
    pub height: u32,
    #[serde(skip)]
    pub dib_bytes: Vec<u8>,
    pub hash: u64,
}

/// A single text or image entry stored in [`ClipboardHistory`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardEntry {
    pub text: String,
    pub color_hex: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<ClipboardImage>,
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

        if let Some(pos) = self
            .entries
            .iter()
            .position(|entry| entry.image.is_none() && entry.text == text)
        {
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
                image: None,
                timestamp_ms,
            },
        );
        self.entries.truncate(self.max_entries);
        true
    }

    /// Inserts an image entry at the front of the history, deduplicated by
    /// content hash and bounded to at most [`MAX_IMAGE_ENTRIES`] images.
    ///
    /// Returns `true` if the front entry changed.
    pub fn push_image(&mut self, image: ClipboardImage, timestamp_ms: u64) -> bool {
        if self.max_entries == 0
            || image.dib_bytes.is_empty()
            || image.dib_bytes.len() > MAX_IMAGE_BYTES
            || image.width == 0
            || image.height == 0
        {
            return false;
        }

        if let Some(pos) = self.entries.iter().position(|entry| {
            entry
                .image
                .as_ref()
                .is_some_and(|img| img.hash == image.hash)
        }) {
            if pos == 0 {
                return false;
            }
            let mut existing = self.entries.remove(pos);
            existing.timestamp_ms = timestamp_ms;
            self.entries.insert(0, existing);
            return true;
        }

        let label = format!("Image {}×{}", image.width, image.height);
        self.entries.insert(
            0,
            ClipboardEntry {
                text: label,
                color_hex: None,
                image: Some(image),
                timestamp_ms,
            },
        );

        let mut images_seen = 0usize;
        self.entries.retain(|entry| {
            if entry.image.is_some() {
                images_seen += 1;
                images_seen <= MAX_IMAGE_ENTRIES
            } else {
                true
            }
        });
        self.entries.truncate(self.max_entries);
        true
    }

    /// Looks up a stored image's raw `CF_DIB` bytes by its content hash.
    #[must_use]
    pub fn image_by_hash(&self, hash: u64) -> Option<&ClipboardImage> {
        self.entries
            .iter()
            .find_map(|entry| entry.image.as_ref().filter(|img| img.hash == hash))
    }

    /// Persists text entries in the history to `path` as JSON.
    ///
    /// Image payloads are omitted so the file stays small and fast.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let persisted: Vec<&ClipboardEntry> = self
            .entries
            .iter()
            .filter(|entry| entry.image.is_none())
            .collect();
        let bytes = serde_json::to_vec(&persisted)
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, bytes)?;
        if fs::rename(&tmp, path).is_err() {
            fs::write(path, fs::read(&tmp)?)?;
            let _ = fs::remove_file(&tmp);
        }
        Ok(())
    }

    /// Loads persisted text entries from `path`, returning an empty history if
    /// the file does not exist or cannot be parsed.
    #[must_use]
    pub fn load(path: &Path, max_entries: usize) -> Self {
        let mut history = Self::new(max_entries);
        let Ok(bytes) = fs::read(path) else {
            return history;
        };
        let Ok(entries) = serde_json::from_slice::<Vec<ClipboardEntry>>(&bytes) else {
            return history;
        };
        for entry in entries.into_iter().rev() {
            if entry.image.is_none() {
                history.push(entry.text, entry.timestamp_ms);
            }
        }
        history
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

/// Returns the Windows clipboard sequence number, which increments each time
/// the clipboard's contents change, without opening or locking the clipboard.
#[must_use]
pub fn sequence_number() -> u32 {
    // SAFETY: `GetClipboardSequenceNumber` is a lock-free Win32 query with no
    // preconditions or handle ownership.
    unsafe { GetClipboardSequenceNumber() }
}

/// Returns `true` if Unicode text (`CF_UNICODETEXT`) is currently available on
/// the clipboard, without opening or locking it.
#[must_use]
pub fn has_text() -> bool {
    // SAFETY: `IsClipboardFormatAvailable` is a lock-free Win32 query.
    unsafe { IsClipboardFormatAvailable(u32::from(CF_UNICODETEXT.0)).is_ok() }
}

/// Returns `true` if a bitmap image (`CF_DIB`) is currently available on the
/// clipboard, without opening or locking it.
#[must_use]
pub fn has_image() -> bool {
    // SAFETY: `IsClipboardFormatAvailable` is a lock-free Win32 query.
    unsafe { IsClipboardFormatAvailable(u32::from(CF_DIB.0)).is_ok() }
}

/// Parses `(width, height)` from a `CF_DIB` buffer starting with a Win32
/// `BITMAPINFOHEADER` (40+ bytes).
#[must_use]
pub fn parse_dib_dimensions(dib: &[u8]) -> Option<(u32, u32)> {
    if dib.len() < BITMAP_INFO_HEADER_MIN {
        return None;
    }
    let header_size = u32::from_le_bytes(dib[0..4].try_into().ok()?);
    if (header_size as usize) < BITMAP_INFO_HEADER_MIN {
        return None;
    }
    let width = i32::from_le_bytes(dib[4..8].try_into().ok()?);
    let height = i32::from_le_bytes(dib[8..12].try_into().ok()?);
    if width <= 0 || height == 0 {
        return None;
    }
    Some((width as u32, height.unsigned_abs()))
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Reads the current `CF_DIB` image from the Windows clipboard, if available
/// and within [`MAX_IMAGE_BYTES`].
#[must_use]
pub fn read_image() -> Option<ClipboardImage> {
    // SAFETY: Opening the clipboard with `None` associates it with the current
    // task; `ClipboardGuard` guarantees `CloseClipboard` runs on every path.
    unsafe {
        OpenClipboard(None).ok()?;
    }
    let _guard = ClipboardGuard;

    // SAFETY: The clipboard is open on this thread. `GetClipboardData` returns
    // a clipboard-owned global memory handle valid until `CloseClipboard`.
    let handle = unsafe { GetClipboardData(u32::from(CF_DIB.0)).ok()? };
    let hglobal = HGLOBAL(handle.0);

    // SAFETY: `hglobal` is owned by the clipboard; we check its size bounds
    // before reading and unlock before returning.
    unsafe {
        let byte_size = GlobalSize(hglobal);
        if !(BITMAP_INFO_HEADER_MIN..=MAX_IMAGE_BYTES).contains(&byte_size) {
            return None;
        }
        let ptr = GlobalLock(hglobal);
        if ptr.is_null() {
            return None;
        }
        let slice = std::slice::from_raw_parts(ptr.cast::<u8>(), byte_size);
        let dims = parse_dib_dimensions(slice);
        let dib_bytes = dims.map(|_| slice.to_vec());
        let _ = GlobalUnlock(hglobal);
        let ((width, height), dib_bytes) = dims.zip(dib_bytes)?;
        let hash = fnv1a_64(&dib_bytes);
        Some(ClipboardImage {
            width,
            height,
            dib_bytes,
            hash,
        })
    }
}

/// Writes raw `CF_DIB` image bytes back to the Windows clipboard.
#[must_use]
pub fn write_image(dib_bytes: &[u8]) -> bool {
    if dib_bytes.len() < BITMAP_INFO_HEADER_MIN || dib_bytes.len() > MAX_IMAGE_BYTES {
        return false;
    }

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

    // SAFETY: Allocates a moveable global memory block for `dib_bytes`.
    let Ok(hglobal) = (unsafe { GlobalAlloc(GMEM_MOVEABLE, dib_bytes.len()) }) else {
        return false;
    };

    // SAFETY: `hglobal` has `dib_bytes.len()` writable bytes; on error before
    // `SetClipboardData` takes ownership, we free `hglobal`.
    unsafe {
        let ptr = GlobalLock(hglobal);
        if ptr.is_null() {
            let _ = GlobalFree(Some(hglobal));
            return false;
        }
        copy_nonoverlapping(dib_bytes.as_ptr(), ptr.cast::<u8>(), dib_bytes.len());
        let _ = GlobalUnlock(hglobal);

        if SetClipboardData(u32::from(CF_DIB.0), Some(HANDLE(hglobal.0))).is_err() {
            let _ = GlobalFree(Some(hglobal));
            return false;
        }
    }

    true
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

    #[test]
    fn parse_dib_dimensions_handles_valid_top_down_and_invalid_buffers() {
        let mut dib = vec![0u8; 40];
        dib[0..4].copy_from_slice(&40u32.to_le_bytes());
        dib[4..8].copy_from_slice(&1920i32.to_le_bytes());
        dib[8..12].copy_from_slice(&(-1080i32).to_le_bytes());
        assert_eq!(parse_dib_dimensions(&dib), Some((1920, 1080)));
        assert_eq!(parse_dib_dimensions(&[0u8; 16]), None);
    }

    #[test]
    fn push_image_deduplicates_and_caps_image_entries() {
        let mut history = ClipboardHistory::new(10);
        for i in 1..=7u64 {
            let img = ClipboardImage {
                width: 64,
                height: 64,
                dib_bytes: vec![i as u8; 64],
                hash: i,
            };
            assert!(history.push_image(img, i * 10));
        }
        assert_eq!(history.entries().len(), MAX_IMAGE_ENTRIES);
        assert!(history.image_by_hash(7).is_some());
        assert!(history.image_by_hash(1).is_none());

        // Re-pushing an existing image moves it to front without duplicating.
        let dup = ClipboardImage {
            width: 64,
            height: 64,
            dib_bytes: vec![5u8; 64],
            hash: 5,
        };
        assert!(history.push_image(dup, 999));
        assert_eq!(history.entries().len(), MAX_IMAGE_ENTRIES);
        assert_eq!(history.entries()[0].image.as_ref().map(|i| i.hash), Some(5));
    }

    #[test]
    fn save_and_load_persists_text_entries_and_omits_images() {
        let dir = std::env::temp_dir().join(format!("norbanner-clip-test-{}", std::process::id()));
        let path = dir.join("clipboard.json");
        let mut history = ClipboardHistory::new(10);
        history.push("hello".to_owned(), 10);
        history.push_image(
            ClipboardImage {
                width: 32,
                height: 32,
                dib_bytes: vec![1u8; 40],
                hash: 42,
            },
            20,
        );
        history.push("#00ff88".to_owned(), 30);

        assert!(history.save(&path).is_ok());
        let loaded = ClipboardHistory::load(&path, 10);
        let _ = fs::remove_dir_all(&dir);

        assert_eq!(loaded.entries().len(), 2);
        assert_eq!(loaded.entries()[0].text, "#00ff88");
        assert_eq!(loaded.entries()[1].text, "hello");
    }
}
