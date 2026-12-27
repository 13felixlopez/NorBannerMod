//! Recently opened files from Windows' `%APPDATA%\Microsoft\Windows\Recent`
//! shortcut folder, resolved to their real targets.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use windows::{
    Win32::{
        Foundation::MAX_PATH,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
            CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, STGM_READ,
        },
        UI::Shell::{IShellLinkW, SLGP_RAWPATH, ShellLink},
    },
    core::{HSTRING, Interface},
};

/// A recently accessed file or folder resolved from Windows' Recent folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentFile {
    pub name: String,
    pub path: PathBuf,
    pub modified_ms: u64,
}

/// Lists up to `limit` recently opened files/folders that still exist on disk,
/// deduplicated case-insensitively by target path and sorted newest first.
#[must_use]
pub fn list(limit: usize) -> Vec<RecentFile> {
    if limit == 0 {
        return Vec::new();
    }
    let Some(dir) = recent_dir() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };

    let _com = ComGuard::enter();
    let mut items = Vec::new();

    for entry in entries.flatten() {
        let lnk_path = entry.path();
        let is_lnk = lnk_path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"));
        if !is_lnk {
            continue;
        }

        let modified_ms = entry
            .metadata()
            .ok()
            .and_then(|meta| meta.modified().ok())
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |dur| u64::try_from(dur.as_millis()).unwrap_or(u64::MAX));

        let Some(target) = resolve_shortcut(&lnk_path) else {
            continue;
        };
        if !target.exists() {
            continue;
        }

        let name = target
            .file_name()
            .or_else(|| lnk_path.file_stem())
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string();
        if name.is_empty() {
            continue;
        }

        items.push(RecentFile {
            name,
            path: target,
            modified_ms,
        });
    }

    dedup_and_sort(items, limit)
}

/// Deduplicates `items` case-insensitively by target path (keeping the highest
/// `modified_ms`), sorts newest first, and truncates to `limit`.
pub(crate) fn dedup_and_sort(items: Vec<RecentFile>, limit: usize) -> Vec<RecentFile> {
    if limit == 0 {
        return Vec::new();
    }
    let mut by_path: HashMap<String, RecentFile> = HashMap::with_capacity(items.len());
    for item in items {
        let key = item.path.to_string_lossy().to_lowercase();
        by_path
            .entry(key)
            .and_modify(|existing| {
                if item.modified_ms > existing.modified_ms {
                    *existing = item.clone();
                }
            })
            .or_insert(item);
    }

    let mut out: Vec<RecentFile> = by_path.into_values().collect();
    out.sort_by(|a, b| {
        b.modified_ms
            .cmp(&a.modified_ms)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out.truncate(limit);
    out
}

fn recent_dir() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(
        PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Recent"),
    )
}

fn resolve_shortcut(lnk_path: &Path) -> Option<PathBuf> {
    let wide = HSTRING::from(lnk_path.as_os_str());
    // SAFETY: Standard COM shortcut resolution; `wide` outlives `Load` and
    // `buf` is valid for `buf.len()` writable UTF-16 code units.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        file.Load(&wide, STGM_READ).ok()?;

        let mut buf = [0u16; MAX_PATH as usize * 4];
        link.GetPath(&mut buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
            .ok()?;
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        if end == 0 {
            return None;
        }
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..end])))
    }
}

struct ComGuard(bool);

impl ComGuard {
    fn enter() -> Self {
        // SAFETY: Initialises COM on this thread if not already initialised.
        let init =
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }
                .is_ok();
        Self(init)
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: Balances the successful `CoInitializeEx` in `enter`.
            unsafe { CoUninitialize() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dedup_and_sort_keeps_newest_case_insensitively_and_applies_limit() {
        let items = vec![
            RecentFile {
                name: "notes.md".into(),
                path: PathBuf::from(r"C:\Docs\Notes.md"),
                modified_ms: 100,
            },
            RecentFile {
                name: "Notes.md".into(),
                path: PathBuf::from(r"c:\docs\notes.md"),
                modified_ms: 500,
            },
            RecentFile {
                name: "report.pdf".into(),
                path: PathBuf::from(r"C:\Docs\report.pdf"),
                modified_ms: 300,
            },
            RecentFile {
                name: "old.txt".into(),
                path: PathBuf::from(r"C:\Docs\old.txt"),
                modified_ms: 50,
            },
        ];

        let sorted = dedup_and_sort(items, 2);
        assert_eq!(sorted.len(), 2);
        assert_eq!(sorted[0].modified_ms, 500);
        assert_eq!(sorted[0].name, "Notes.md");
        assert_eq!(sorted[1].modified_ms, 300);
        assert_eq!(sorted[1].name, "report.pdf");
    }

    #[test]
    fn dedup_and_sort_with_zero_limit_returns_empty() {
        let items = vec![RecentFile {
            name: "a.txt".into(),
            path: PathBuf::from(r"C:\a.txt"),
            modified_ms: 10,
        }];
        assert!(dedup_and_sort(items, 0).is_empty());
    }
}
