//! Windows Jump Lists: pinned items, recent items, and app tasks from
//! `%APPDATA%\Microsoft\Windows\Recent\AutomaticDestinations` and
//! `CustomDestinations`.
//!
//! Windows identifies each application's Jump List files by a 64-bit reflected
//! CRC-64 hash over the uppercased UTF-16LE AppUserModelID or known-folder
//! substituted executable path.

use std::{
    ffi::c_void,
    path::{Path, PathBuf},
};

use windows::{
    Win32::{
        Foundation::{HWND, MAX_PATH, PROPERTYKEY},
        Storage::EnhancedStorage::PKEY_AppUserModel_ID,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistStream,
            IStream, STGM, STGM_READ, STGM_SHARE_DENY_NONE, STGM_SHARE_EXCLUSIVE, STREAM_SEEK_CUR,
            StructuredStorage::{IStorage, PropVariantToStringAlloc, StgOpenStorage},
        },
        UI::{
            Shell::{
                IShellLinkW,
                PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow},
                SHCreateMemStream, SHGetNameFromIDList, SIGDN_DESKTOPABSOLUTEPARSING,
                SIGDN_FILESYSPATH, SLGP_RAWPATH, ShellExecuteW, ShellLink,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{GUID, HSTRING, Interface, PCWSTR, PWSTR, w},
};

use crate::tracker::APPS_FOLDER;

/// One entry in an application's Jump List (pinned, recent, or task).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JumpItem {
    pub title: String,
    pub target: String,
    pub args: String,
    pub working_dir: String,
}

/// An application's Jump List grouped into pinned items, recent items, and tasks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JumpList {
    pub pinned: Vec<JumpItem>,
    pub recent: Vec<JumpItem>,
    pub tasks: Vec<JumpItem>,
}

/// Reflected CRC-64 polynomial used by Windows Shell for Jump List AppIDs.
const APP_ID_CRC64_POLY: u64 = 0x92C6_4265_D321_39A4;

/// `CLSID_ShellLink` (`{00021401-0000-0000-C000-000000000046}`) in wire bytes.
const SHELL_LINK_CLSID_BYTES: [u8; 16] = [
    0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46,
];

/// Category terminator footer in `.customDestinations-ms` files.
const CUSTOM_DEST_FOOTER: u32 = 0xBABF_FBAB;

/// `PKEY_Title`: `{F29F85E0-4FF9-1068-AB91-08002B27B3D9}`, pid 2.
const PKEY_TITLE: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xf29f85e0_4ff9_1068_ab91_08002b27b3d9),
    pid: 2,
};

/// `PKEY_AppUserModel_IsDestListSeparator`: `{9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}`, pid 6.
const PKEY_IS_SEPARATOR: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
    pid: 6,
};

/// Builds the 256-entry reflected CRC-64 lookup table at compile time.
const fn build_crc64_table() -> [u64; 256] {
    let mut table = [0u64; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut crc = i as u64;
        let mut bit = 0;
        while bit < 8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ APP_ID_CRC64_POLY;
            } else {
                crc >>= 1;
            }
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
}

const CRC64_TABLE: [u64; 256] = build_crc64_table();

/// Computes Windows Shell's 64-bit Jump List AppID hash (reflected CRC-64 over
/// uppercased UTF-16LE bytes, initial value `0xFFFF_FFFF_FFFF_FFFF`, no final XOR).
#[must_use]
pub fn app_id_hash(input: &str) -> u64 {
    let upper = input.to_uppercase();
    let mut crc = u64::MAX;
    for unit in upper.encode_utf16() {
        for byte in unit.to_le_bytes() {
            let idx = ((crc ^ u64::from(byte)) & 0xFF) as usize;
            crc = CRC64_TABLE[idx] ^ (crc >> 8);
        }
    }
    crc
}

/// Parsed record from the `DestList` stream inside an `.automaticDestinations-ms` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DestListEntry {
    pub entry_id: u64,
    pub access_time: u64,
    pub pin_status: i32,
    pub path: String,
}

/// Parses a `DestList` stream buffer supporting Windows 7/8 (version 1) and
/// Windows 10/11 (version 3 and 4) formats. Truncated or corrupt inputs stop
/// cleanly without panicking.
pub(crate) fn parse_dest_list(data: &[u8]) -> Vec<DestListEntry> {
    const HEADER_LEN: usize = 32;
    if data.len() < HEADER_LEN {
        return Vec::new();
    }
    let version = read_u32_le(data, 0).unwrap_or(0);
    let total_entries = read_u32_le(data, 4).unwrap_or(0) as usize;
    if total_entries == 0 {
        return Vec::new();
    }

    let (fixed_len, trailing_len) = match version {
        1 => (112usize, 0usize),
        3 | 4 => (128usize, 4usize),
        _ => return Vec::new(),
    };

    let mut entries = Vec::with_capacity(total_entries.min(256));
    let mut offset = HEADER_LEN;

    for _ in 0..total_entries {
        let Some(len_offset) = offset.checked_add(fixed_len) else {
            break;
        };
        let Some(str_offset) = len_offset.checked_add(2) else {
            break;
        };
        if str_offset > data.len() {
            break;
        }

        let Some(entry_id) = read_u64_le(data, offset + 88) else {
            break;
        };
        let Some(access_time) = read_u64_le(data, offset + 100) else {
            break;
        };
        let Some(pin_status) = read_i32_le(data, offset + 108) else {
            break;
        };
        let Some(char_len) = read_u16_le(data, len_offset) else {
            break;
        };

        let Some(byte_len) = usize::from(char_len).checked_mul(2) else {
            break;
        };
        let Some(str_end) = str_offset.checked_add(byte_len) else {
            break;
        };
        let Some(next_offset) = str_end.checked_add(trailing_len) else {
            break;
        };
        if next_offset > data.len() {
            break;
        }

        let utf16: Vec<u16> = data[str_offset..str_end]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&chunk| u16::from_le_bytes(chunk))
            .collect();
        let path = String::from_utf16_lossy(&utf16)
            .trim_end_matches('\0')
            .to_string();

        entries.push(DestListEntry {
            entry_id,
            access_time,
            pin_status,
            path,
        });
        offset = next_offset;
    }

    entries
}

/// Sorts parsed `DestList` entries into `(pinned, recent)` lists.
/// Pinned entries (`pin_status >= 0`) are sorted ascending by `pin_status`;
/// recent entries (`pin_status < 0`) are sorted descending by `access_time`.
pub(crate) fn partition_dest_entries(
    entries: Vec<DestListEntry>,
) -> (Vec<DestListEntry>, Vec<DestListEntry>) {
    let mut pinned = Vec::new();
    let mut recent = Vec::new();
    for entry in entries {
        if entry.pin_status >= 0 {
            pinned.push(entry);
        } else {
            recent.push(entry);
        }
    }
    pinned.sort_by_key(|entry| entry.pin_status);
    recent.sort_by_key(|entry| std::cmp::Reverse(entry.access_time));
    (pinned, recent)
}

/// Reads the explicit `AppUserModelID` property (`PKEY_AppUserModel_ID`) from a
/// live window via `SHGetPropertyStoreForWindow`.
#[must_use]
pub fn window_app_id(hwnd: isize) -> Option<String> {
    if hwnd == 0 {
        return None;
    }
    let _com = ComGuard::enter();
    // SAFETY: `SHGetPropertyStoreForWindow` queries a live or invalid HWND
    // safely; the returned COM property store and CoTaskMem string are freed.
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(HWND(hwnd as *mut _)).ok()?;
        let value = store.GetValue(&PKEY_AppUserModel_ID).ok()?;
        let raw = PropVariantToStringAlloc(&value).ok()?;
        let text = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0.cast::<c_void>()));
        text.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }
}

/// Reads the Jump List (pinned items, recent items, and tasks) for `app_id`.
#[must_use]
pub fn for_app(app_id: &str) -> JumpList {
    for_candidates(&[app_id])
}

/// Reads the Jump List by trying all candidate identifiers (window AUMID,
/// `app_id`, executable path, pin id, Start Menu app id) in priority order.
#[must_use]
pub fn for_candidates(candidates: &[&str]) -> JumpList {
    let Some(recent_dir) = windows_recent_dir() else {
        return JumpList::default();
    };
    let mut hashes = Vec::new();
    for candidate in candidates {
        for hash in candidate_hashes(candidate) {
            if !hashes.contains(&hash) {
                hashes.push(hash);
            }
        }
    }
    if hashes.is_empty() {
        return JumpList::default();
    }

    let _com = ComGuard::enter();
    let auto_dir = recent_dir.join("AutomaticDestinations");
    let custom_dir = recent_dir.join("CustomDestinations");

    let mut list = JumpList::default();

    for &hash in &hashes {
        let auto_path = auto_dir.join(format!("{hash:016x}.automaticDestinations-ms"));
        if auto_path.is_file() {
            let (pinned, recent) = read_automatic_destinations(&auto_path);
            if !pinned.is_empty() || !recent.is_empty() {
                list.pinned = pinned;
                list.recent = recent;
                break;
            }
        }
    }

    for &hash in &hashes {
        let custom_path = custom_dir.join(format!("{hash:016x}.customDestinations-ms"));
        if custom_path.is_file() {
            let custom = read_custom_destinations(&custom_path);
            if !custom.is_empty() {
                merge_unique_items(&mut list.pinned, custom.pinned, &[]);
                merge_unique_items(&mut list.recent, custom.recent, &list.pinned);
                merge_unique_items(&mut list.tasks, custom.tasks, &[]);
                break;
            }
        }
    }

    list
}

impl JumpList {
    fn is_empty(&self) -> bool {
        self.pinned.is_empty() && self.recent.is_empty() && self.tasks.is_empty()
    }
}

fn merge_unique_items(dest: &mut Vec<JumpItem>, incoming: Vec<JumpItem>, also_skip: &[JumpItem]) {
    for item in incoming {
        let duplicate = dest
            .iter()
            .chain(also_skip.iter())
            .any(|existing| same_jump_item(existing, &item));
        if !duplicate {
            dest.push(item);
        }
    }
}

fn same_jump_item(a: &JumpItem, b: &JumpItem) -> bool {
    a.target.eq_ignore_ascii_case(&b.target) && a.args.eq_ignore_ascii_case(&b.args)
}

/// Launches a [`JumpItem`] via `ShellExecuteW`. Returns whether Windows accepted it.
#[must_use]
pub fn launch(item: &JumpItem) -> bool {
    if item.target.is_empty() {
        return false;
    }
    let target = HSTRING::from(&item.target);
    let args = (!item.args.is_empty()).then(|| HSTRING::from(&item.args));
    let dir = (!item.working_dir.is_empty()).then(|| HSTRING::from(&item.working_dir));

    // SAFETY: All HSTRING buffers remain live for the duration of ShellExecuteW.
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &target,
            args.as_ref().map_or(PCWSTR::null(), |s| PCWSTR(s.as_ptr())),
            dir.as_ref().map_or(PCWSTR::null(), |s| PCWSTR(s.as_ptr())),
            SW_SHOWNORMAL,
        )
    };
    (result.0 as isize) > 32
}

/// Computes candidate AppID hashes from `app_id`, including KNOWNFOLDERID GUID
/// substitutions and well-known Windows AUMIDs for common executables.
fn candidate_hashes(app_id: &str) -> Vec<u64> {
    let stripped = strip_apps_folder(app_id).trim();
    if stripped.is_empty() {
        return Vec::new();
    }

    let mut hashes = Vec::new();
    let mut push = |value: &str| {
        let hash = app_id_hash(value);
        if !hashes.contains(&hash) {
            hashes.push(hash);
        }
    };

    push(stripped);

    let normalized = stripped.replace('/', "\\");
    if normalized != stripped {
        push(&normalized);
    }

    for substituted in substitute_known_folders(&normalized) {
        push(&substituted);
    }

    if let Some(exe_name) = normalized.rsplit('\\').next() {
        for &aumid in known_exe_aumids(exe_name) {
            push(aumid);
        }
    }

    hashes
}

/// Well-known Windows AUMIDs for popular executables whose Jump List files are
/// keyed by AUMID rather than executable path (allowing Jump Lists to work even
/// when the app is pinned and closed).
fn known_exe_aumids(exe_name: &str) -> &'static [&'static str] {
    match exe_name.to_ascii_lowercase().as_str() {
        "excel.exe" => &["Microsoft.Office.EXCEL.EXE.15"],
        "winword.exe" => &["Microsoft.Office.WINWORD.EXE.15"],
        "powerpnt.exe" => &["Microsoft.Office.POWERPNT.EXE.15"],
        "outlook.exe" => &[
            "Microsoft.Office.OUTLOOK.EXE.15",
            "Microsoft.Office.OUTLOOK.EXE.16",
        ],
        "msaccess.exe" => &["Microsoft.Office.MSACCESS.EXE.15"],
        "onenote.exe" => &["Microsoft.Office.ONENOTE.EXE.15"],
        "code.exe" => &["Microsoft.VisualStudioCode"],
        "msedge.exe" => &["MSEdge"],
        "chrome.exe" => &["Chrome"],
        "explorer.exe" => &["Microsoft.Windows.Explorer"],
        "windowsterminal.exe" => &["Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"],
        "notepad.exe" => &["{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\notepad.exe"],
        _ => &[],
    }
}

fn strip_apps_folder(app_id: &str) -> &str {
    if app_id.len() >= APPS_FOLDER.len()
        && app_id[..APPS_FOLDER.len()].eq_ignore_ascii_case(APPS_FOLDER)
    {
        &app_id[APPS_FOLDER.len()..]
    } else {
        app_id
    }
}

/// Substitutes common Windows known folder prefixes with their KNOWNFOLDERID GUIDs.
fn substitute_known_folders(path: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rules: Vec<(String, &'static str)> = Vec::new();

    if let Ok(sys_root) = std::env::var("SystemRoot") {
        let root = sys_root.trim_end_matches('\\');
        rules.push((
            format!("{root}\\System32"),
            "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}",
        ));
        rules.push((
            format!("{root}\\SysWOW64"),
            "{D65231B0-B2F1-4857-A4CE-A8E7C6EA7D27}",
        ));
        rules.push((root.to_string(), "{F38BF404-1D43-42F2-9305-67DE0B28FC23}"));
    }
    if let Ok(pf86) = std::env::var("ProgramFiles(x86)") {
        let pf86 = pf86.trim_end_matches('\\');
        rules.push((
            format!("{pf86}\\Common Files"),
            "{DE974D24-D9C6-4D3E-BF91-F4455120B917}",
        ));
        rules.push((pf86.to_string(), "{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}"));
    }
    if let Ok(pf) = std::env::var("ProgramFiles") {
        let pf = pf.trim_end_matches('\\');
        rules.push((
            format!("{pf}\\Common Files"),
            "{6365D5A7-0F0D-45E5-87F6-0DA56B6A4F7D}",
        ));
        rules.push((pf.to_string(), "{6D809377-6AF0-444B-8957-A3773F02200E}"));
        rules.push((pf.to_string(), "{905E63B6-C1BF-494E-B29C-65B732D3D21A}"));
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        rules.push((
            local.trim_end_matches('\\').to_string(),
            "{F1B32785-6FBA-4FCF-9D55-7B8E7F157091}",
        ));
    }
    if let Ok(roaming) = std::env::var("APPDATA") {
        rules.push((
            roaming.trim_end_matches('\\').to_string(),
            "{3EB685DB-65F9-4CF6-A03A-E3EF65729F3D}",
        ));
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        rules.push((
            profile.trim_end_matches('\\').to_string(),
            "{5E6C858F-0E22-4760-9AFE-EA3317B67173}",
        ));
    }

    // Match more specific (longer) folder prefixes first.
    rules.sort_by_key(|rule| std::cmp::Reverse(rule.0.len()));

    let path_lower = path.to_lowercase();
    for (prefix, guid) in rules {
        if prefix.is_empty() {
            continue;
        }
        let prefix_lower = prefix.to_lowercase();
        if path_lower.starts_with(&prefix_lower) {
            let rest = &path[prefix.len()..];
            if rest.is_empty() || rest.starts_with('\\') {
                out.push(format!("{guid}{rest}"));
            }
        }
    }

    out
}

fn windows_recent_dir() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(
        PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Recent"),
    )
}

/// Opens an `.automaticDestinations-ms` compound storage file and extracts
/// `(pinned, recent)` items.
fn read_automatic_destinations(path: &Path) -> (Vec<JumpItem>, Vec<JumpItem>) {
    let wide = HSTRING::from(path.as_os_str());
    let mode = STGM(STGM_READ.0 | STGM_SHARE_DENY_NONE.0);

    // SAFETY: `wide` outlives `StgOpenStorage`; the returned `IStorage` COM
    // interface is released on drop.
    let Ok(storage) = (unsafe { StgOpenStorage(&wide, None, mode, None, 0) }) else {
        return (Vec::new(), Vec::new());
    };

    let Some(dest_bytes) = read_storage_stream(&storage, "DestList") else {
        return (Vec::new(), Vec::new());
    };
    let (pinned_entries, recent_entries) = partition_dest_entries(parse_dest_list(&dest_bytes));

    let load_list = |entries: Vec<DestListEntry>| -> Vec<JumpItem> {
        entries
            .into_iter()
            .filter_map(|entry| {
                let stream_name = format!("{:x}", entry.entry_id);
                let item = open_storage_stream(&storage, &stream_name)
                    .and_then(|stream| load_shell_link(&stream, Some(&entry.path)))?;
                if !is_valid_local_or_virtual(&item.target) {
                    return None;
                }
                Some(item)
            })
            .collect()
    };

    (load_list(pinned_entries), load_list(recent_entries))
}

/// Returns false for local filesystem paths (e.g. `C:\...`) that no longer exist.
fn is_valid_local_or_virtual(target: &str) -> bool {
    if target.is_empty() {
        return false;
    }
    let bytes = target.as_bytes();
    let is_drive_path =
        bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\';
    if is_drive_path {
        Path::new(target).exists()
    } else {
        true
    }
}

fn open_storage_stream(storage: &IStorage, name: &str) -> Option<IStream> {
    let wide = HSTRING::from(name);
    let mode = STGM(STGM_READ.0 | STGM_SHARE_EXCLUSIVE.0);
    // SAFETY: `storage` is a live COM object; `wide` outlives the call.
    unsafe { storage.OpenStream(&wide, None, mode, 0).ok() }
}

fn read_storage_stream(storage: &IStorage, name: &str) -> Option<Vec<u8>> {
    let stream = open_storage_stream(storage, name)?;
    let mut out = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let mut read = 0u32;
        // SAFETY: `chunk` is valid for `chunk.len()` writable bytes.
        let hr = unsafe {
            stream.Read(
                chunk.as_mut_ptr().cast::<c_void>(),
                chunk.len() as u32,
                Some(&mut read),
            )
        };
        if hr.is_err() {
            return None;
        }
        if read == 0 {
            break;
        }
        out.extend_from_slice(&chunk[..read as usize]);
        // Guard against malformed multi-megabyte DestList streams.
        if out.len() > 8 * 1024 * 1024 {
            break;
        }
    }
    Some(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CustomCategoryKind {
    Pinned,
    Recent,
    Tasks,
}

/// Classifies a custom category item into Pinned, Recent, or Tasks based on its
/// category title and whether the item points to a file/project target.
pub(crate) fn classify_custom_category(category_name: &str, item: &JumpItem) -> CustomCategoryKind {
    let lower = category_name.to_ascii_lowercase();
    if lower.contains("pin") || lower.contains("fijad") {
        CustomCategoryKind::Pinned
    } else if lower.contains("recent") || lower.contains("recient") || lower.contains("frequent") {
        CustomCategoryKind::Recent
    } else if lower.contains("task") || lower.contains("tarea") {
        CustomCategoryKind::Tasks
    } else if item_has_file_target(item) {
        CustomCategoryKind::Recent
    } else {
        CustomCategoryKind::Tasks
    }
}

/// Returns whether `item` represents a document/project/folder target rather
/// than an executable command/task.
fn item_has_file_target(item: &JumpItem) -> bool {
    if item.target.is_empty() {
        return false;
    }
    let target_lower = item.target.to_ascii_lowercase();
    if target_lower.ends_with(".exe") && !item.args.is_empty() {
        return false;
    }
    if target_lower.ends_with(".exe") {
        return false;
    }
    true
}

/// Parses `.customDestinations-ms` into pinned, recent, and task items.
/// Uses structured category parsing first, falling back to a signature scan if
/// structured parsing yields nothing.
fn read_custom_destinations(path: &Path) -> JumpList {
    let Ok(bytes) = std::fs::read(path) else {
        return JumpList::default();
    };
    if bytes.len() < 12 {
        return JumpList::default();
    }

    if let Some(parsed) = parse_custom_destinations_structured(&bytes)
        && !parsed.is_empty()
    {
        return parsed;
    }

    JumpList {
        tasks: read_custom_destinations_fallback(&bytes),
        ..JumpList::default()
    }
}

/// Structured parser for the Windows `.customDestinations-ms` binary format:
/// 12-byte header followed by `category_count` typed categories (0 = Custom,
/// 1 = Known, 2 = Tasks), each terminated by `0xBABFFBAB`.
fn parse_custom_destinations_structured(bytes: &[u8]) -> Option<JumpList> {
    if bytes.len() < 12 {
        return None;
    }
    let category_count = read_u32_le(bytes, 4)? as usize;
    if category_count == 0 || category_count > 64 {
        return None;
    }

    let mut list = JumpList::default();
    let mut cursor = 12usize;

    for _ in 0..category_count {
        let Some(category_type) = read_u32_le(bytes, cursor) else {
            break;
        };
        cursor += 4;

        match category_type {
            0 => {
                // Custom category: name_len (u16), UTF-16LE name, item_count (u32), items...
                let name_len = usize::from(read_u16_le(bytes, cursor)?);
                cursor += 2;
                let byte_len = name_len.checked_mul(2)?;
                let name_end = cursor.checked_add(byte_len)?;
                if name_end > bytes.len() {
                    break;
                }
                let utf16: Vec<u16> = bytes[cursor..name_end]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&chunk| u16::from_le_bytes(chunk))
                    .collect();
                let name = String::from_utf16_lossy(&utf16)
                    .trim_end_matches('\0')
                    .to_string();
                cursor = name_end;

                let item_count = read_u32_le(bytes, cursor)? as usize;
                cursor += 4;
                if item_count > 512 {
                    break;
                }

                let Some((items, next_cursor)) =
                    read_serialized_shell_links(bytes, cursor, item_count)
                else {
                    break;
                };
                cursor = next_cursor;

                for item in items {
                    if !is_valid_local_or_virtual(&item.target) {
                        continue;
                    }
                    match classify_custom_category(&name, &item) {
                        CustomCategoryKind::Pinned => list.pinned.push(item),
                        CustomCategoryKind::Recent => list.recent.push(item),
                        CustomCategoryKind::Tasks => list.tasks.push(item),
                    }
                }
            }
            1 => {
                // Known category: known_id (u32: 1=Frequent, 2=Recent).
                let _known_id = read_u32_le(bytes, cursor)?;
                cursor += 4;
            }
            2 => {
                // Tasks category: item_count (u32), items...
                let item_count = read_u32_le(bytes, cursor)? as usize;
                cursor += 4;
                if item_count > 512 {
                    break;
                }
                let Some((items, next_cursor)) =
                    read_serialized_shell_links(bytes, cursor, item_count)
                else {
                    break;
                };
                cursor = next_cursor;

                for item in items {
                    if is_valid_local_or_virtual(&item.target) {
                        list.tasks.push(item);
                    }
                }
            }
            _ => break,
        }

        if read_u32_le(bytes, cursor) == Some(CUSTOM_DEST_FOOTER) {
            cursor += 4;
        }
    }

    Some(list)
}

/// Reads `count` consecutive `[CLSID_ShellLink (16)] [IShellLinkW stream]`
/// blocks starting at `cursor` and returns the parsed items plus the updated
/// byte offset.
fn read_serialized_shell_links(
    bytes: &[u8],
    mut cursor: usize,
    count: usize,
) -> Option<(Vec<JumpItem>, usize)> {
    let mut items = Vec::with_capacity(count.min(64));
    for _ in 0..count {
        let clsid_end = cursor.checked_add(16)?;
        if bytes.get(cursor..clsid_end)? != SHELL_LINK_CLSID_BYTES {
            return None;
        }
        cursor = clsid_end;
        let slice = bytes.get(cursor..)?;
        // SAFETY: `SHCreateMemStream` copies `slice` into a COM-owned memory stream.
        let stream = unsafe { SHCreateMemStream(Some(slice)) }?;
        let (maybe_item, consumed) = load_shell_link_with_size(&stream, None)?;
        if consumed == 0 {
            return None;
        }
        if let Some(item) = maybe_item
            && !item.target.is_empty()
        {
            items.push(item);
        }
        cursor = cursor.checked_add(consumed)?;
    }
    Some((items, cursor))
}

/// Fallback scanner for `.customDestinations-ms` files that extracts serialized
/// `IShellLinkW` blocks by CLSID signature.
fn read_custom_destinations_fallback(bytes: &[u8]) -> Vec<JumpItem> {
    if bytes.len() < 48 {
        return Vec::new();
    }

    // Serialized ShellLink blocks in CustomDestinations appear as:
    // [CLSID_ShellLink (16)] [HeaderSize = 0x4C (4)] [CLSID_ShellLink (16)].
    let mut signature = [0u8; 36];
    signature[..16].copy_from_slice(&SHELL_LINK_CLSID_BYTES);
    signature[16..20].copy_from_slice(&0x0000_004Cu32.to_le_bytes());
    signature[20..36].copy_from_slice(&SHELL_LINK_CLSID_BYTES);

    let mut tasks = Vec::new();
    let mut cursor = 0usize;

    while let Some(pos) = find_subsequence(&bytes[cursor..], &signature) {
        let link_start = cursor + pos + 16;
        let slice = &bytes[link_start..];
        // SAFETY: `SHCreateMemStream` copies `slice` into a COM-owned memory stream.
        if let Some(stream) = unsafe { SHCreateMemStream(Some(slice)) }
            && let Some(item) = load_shell_link(&stream, None)
            && !item.target.is_empty()
            && is_valid_local_or_virtual(&item.target)
        {
            tasks.push(item);
        }
        cursor = link_start + 4;
    }

    tasks
}

fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Loads an `IShellLinkW` from `stream` via `IPersistStream::Load` and extracts
/// its metadata into a [`JumpItem`].
fn load_shell_link(stream: &IStream, fallback_path: Option<&str>) -> Option<JumpItem> {
    load_shell_link_with_size(stream, fallback_path).and_then(|(item, _)| item)
}

/// Loads an `IShellLinkW` from `stream`, returning `(maybe_item, bytes_consumed)`.
/// Returns `Some((None, consumed))` for separators or entries without a target
/// so callers parsing sequential streams stay aligned.
fn load_shell_link_with_size(
    stream: &IStream,
    fallback_path: Option<&str>,
) -> Option<(Option<JumpItem>, usize)> {
    // SAFETY: Standard COM instantiation and interface queries on live objects.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistStream = link.cast().ok()?;
        persist.Load(stream).ok()?;
        let mut pos = 0u64;
        stream.Seek(0, STREAM_SEEK_CUR, Some(&raw mut pos)).ok()?;
        let consumed = usize::try_from(pos).ok()?;

        if is_separator(&link) {
            return Some((None, consumed));
        }

        let mut target = read_link_path(&link);
        if target.is_empty()
            && let Some(fallback) = fallback_path
        {
            target = fallback.to_string();
        }
        if target.is_empty() {
            return Some((None, consumed));
        }

        let args = read_link_string(|buf| link.GetArguments(buf));
        let working_dir = read_link_string(|buf| link.GetWorkingDirectory(buf));

        let title = read_link_title(&link)
            .filter(|t| !t.is_empty())
            .or_else(|| {
                let desc = read_link_string(|buf| link.GetDescription(buf));
                (!desc.is_empty()).then_some(desc)
            })
            .or_else(|| title_from_path(&target))
            .unwrap_or_else(|| target.clone());

        Some((
            Some(JumpItem {
                title,
                target,
                args,
                working_dir,
            }),
            consumed,
        ))
    }
}

unsafe fn is_separator(link: &IShellLinkW) -> bool {
    let Ok(store) = link.cast::<IPropertyStore>() else {
        return false;
    };
    // SAFETY: `store` is a valid COM property store from `link`.
    let Ok(value) = (unsafe { store.GetValue(&PKEY_IS_SEPARATOR) }) else {
        return false;
    };
    // VT_BOOL (-1 / non-zero) indicates a Jump List separator item.
    // SAFETY: Reading `PropVariantToStringAlloc` safely handles any variant type.
    unsafe {
        let Ok(raw) = PropVariantToStringAlloc(&value) else {
            return false;
        };
        let text = raw.to_string().unwrap_or_default();
        CoTaskMemFree(Some(raw.0.cast::<c_void>()));
        text.eq_ignore_ascii_case("true") || text == "-1" || text == "1"
    }
}

unsafe fn read_link_title(link: &IShellLinkW) -> Option<String> {
    let store: IPropertyStore = link.cast().ok()?;
    // SAFETY: `store` is valid; string allocated by PropVariantToStringAlloc is freed below.
    unsafe {
        let value = store.GetValue(&PKEY_TITLE).ok()?;
        let raw = PropVariantToStringAlloc(&value).ok()?;
        let text = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0.cast::<c_void>()));
        text.map(|s| s.trim().to_string())
    }
}

unsafe fn read_link_path(link: &IShellLinkW) -> String {
    let mut buf = [0u16; MAX_PATH as usize * 4];
    // SAFETY: Buffer is writable for `buf.len()` u16 elements.
    if unsafe { link.GetPath(&mut buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32) }.is_ok() {
        let text = wide_buf_to_string(&buf);
        if !text.is_empty() {
            return text;
        }
    }
    // Fallback to PIDL parsing name for virtual / non-filesystem items.
    // SAFETY: PIDL and display-name strings returned by Shell are freed with CoTaskMemFree.
    unsafe {
        if let Ok(pidl) = link.GetIDList()
            && !pidl.is_null()
        {
            let resolved = SHGetNameFromIDList(pidl, SIGDN_FILESYSPATH)
                .or_else(|_| SHGetNameFromIDList(pidl, SIGDN_DESKTOPABSOLUTEPARSING))
                .ok()
                .and_then(|pwstr| take_pwstr(pwstr));
            CoTaskMemFree(Some(pidl.cast::<c_void>()));
            if let Some(path) = resolved {
                return path;
            }
        }
    }
    String::new()
}

fn read_link_string(fill: impl FnOnce(&mut [u16]) -> windows::core::Result<()>) -> String {
    let mut buf = [0u16; 1024];
    if fill(&mut buf).is_ok() {
        wide_buf_to_string(&buf)
    } else {
        String::new()
    }
}

fn wide_buf_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

unsafe fn take_pwstr(text: PWSTR) -> Option<String> {
    if text.is_null() {
        return None;
    }
    // SAFETY: Caller guarantees `text` was allocated via CoTaskMemAlloc.
    unsafe {
        let value = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast::<c_void>()));
        value.filter(|s| !s.is_empty())
    }
}

fn title_from_path(path: &str) -> Option<String> {
    let p = Path::new(path);
    p.file_name()
        .or_else(|| p.file_stem())
        .and_then(|s| s.to_str())
        .map(str::to_string)
        .filter(|s| !s.is_empty())
}

fn read_u16_le(data: &[u8], offset: usize) -> Option<u16> {
    let bytes: [u8; 2] = data.get(offset..offset.checked_add(2)?)?.try_into().ok()?;
    Some(u16::from_le_bytes(bytes))
}

fn read_u32_le(data: &[u8], offset: usize) -> Option<u32> {
    let bytes: [u8; 4] = data.get(offset..offset.checked_add(4)?)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
}

fn read_i32_le(data: &[u8], offset: usize) -> Option<i32> {
    let bytes: [u8; 4] = data.get(offset..offset.checked_add(4)?)?.try_into().ok()?;
    Some(i32::from_le_bytes(bytes))
}

fn read_u64_le(data: &[u8], offset: usize) -> Option<u64> {
    let bytes: [u8; 8] = data.get(offset..offset.checked_add(8)?)?.try_into().ok()?;
    Some(u64::from_le_bytes(bytes))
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

    fn build_dest_list(version: u32, records: &[(u64, u64, i32, &str)]) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(&version.to_le_bytes());
        buf.extend_from_slice(&(records.len() as u32).to_le_bytes());
        let pinned_count = records.iter().filter(|r| r.2 >= 0).count() as u32;
        buf.extend_from_slice(&pinned_count.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&0u64.to_le_bytes());
        buf.extend_from_slice(&0u64.to_le_bytes());

        let fixed_len = if version == 1 { 112 } else { 128 };
        let trailing_len = if version == 1 { 0 } else { 4 };

        for &(entry_id, access_time, pin_status, path) in records {
            let mut header = vec![0u8; fixed_len];
            header[88..96].copy_from_slice(&entry_id.to_le_bytes());
            header[100..108].copy_from_slice(&access_time.to_le_bytes());
            header[108..112].copy_from_slice(&pin_status.to_le_bytes());
            buf.extend_from_slice(&header);

            let utf16: Vec<u16> = path.encode_utf16().collect();
            buf.extend_from_slice(&(utf16.len() as u16).to_le_bytes());
            for unit in utf16 {
                buf.extend_from_slice(&unit.to_le_bytes());
            }
            buf.resize(buf.len() + trailing_len, 0);
        }
        buf
    }

    #[test]
    fn app_id_hash_matches_known_windows_shell_vectors() {
        assert_eq!(
            app_id_hash("Microsoft.Windows.Explorer"),
            0xf01b_4d95_cf55_d32a
        );
        assert_eq!(
            app_id_hash("{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\notepad.exe"),
            0x9b9c_dc69_c1c2_4e2b
        );
    }

    #[test]
    fn app_id_hash_is_case_insensitive() {
        assert_eq!(
            app_id_hash("microsoft.windows.explorer"),
            app_id_hash("MICROSOFT.WINDOWS.EXPLORER")
        );
    }

    #[test]
    fn parse_dest_list_reads_win10_11_records_and_sorts_pinned_and_recent() {
        let data = build_dest_list(
            3,
            &[
                (1, 100, -1, r"C:\docs\older.txt"),
                (2, 500, 1, r"C:\docs\pin_second.txt"),
                (3, 300, -1, r"C:\docs\newer.txt"),
                (4, 200, 0, r"C:\docs\pin_first.txt"),
            ],
        );

        let parsed = parse_dest_list(&data);
        assert_eq!(parsed.len(), 4);

        let (pinned, recent) = partition_dest_entries(parsed);
        assert_eq!(
            pinned.iter().map(|e| e.entry_id).collect::<Vec<_>>(),
            vec![4, 2]
        );
        assert_eq!(
            recent.iter().map(|e| e.entry_id).collect::<Vec<_>>(),
            vec![3, 1]
        );
        assert_eq!(pinned[0].path, r"C:\docs\pin_first.txt");
        assert_eq!(recent[0].path, r"C:\docs\newer.txt");
    }

    #[test]
    fn parse_dest_list_reads_win7_version_1_records() {
        let data = build_dest_list(1, &[(7, 999, -1, r"C:\legacy.doc")]);
        let parsed = parse_dest_list(&data);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].entry_id, 7);
        assert_eq!(parsed[0].access_time, 999);
        assert_eq!(parsed[0].pin_status, -1);
        assert_eq!(parsed[0].path, r"C:\legacy.doc");
    }

    #[test]
    fn parse_dest_list_handles_empty_truncated_and_corrupt_buffers() {
        assert!(parse_dest_list(&[]).is_empty());
        assert!(parse_dest_list(&[0u8; 16]).is_empty());

        // Unsupported version.
        let mut bad_version = [0u8; 64];
        bad_version[0..4].copy_from_slice(&99u32.to_le_bytes());
        bad_version[4..8].copy_from_slice(&1u32.to_le_bytes());
        assert!(parse_dest_list(&bad_version).is_empty());

        // Truncated right in the middle of the second record.
        let valid = build_dest_list(
            4,
            &[
                (1, 100, -1, r"C:\first.txt"),
                (2, 200, -1, r"C:\second.txt"),
            ],
        );
        let truncated = &valid[..valid.len() - 10];
        let parsed = parse_dest_list(truncated);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].entry_id, 1);

        // Corrupt string length claiming 65535 chars on a tiny buffer.
        let mut corrupt = build_dest_list(3, &[(1, 100, -1, "a")]);
        corrupt[32 + 128..32 + 130].copy_from_slice(&u16::MAX.to_le_bytes());
        assert!(parse_dest_list(&corrupt).is_empty());
    }

    #[test]
    fn candidate_hashes_include_known_aumids_for_excel_and_vscode() {
        let excel = candidate_hashes(r"C:\Program Files\Microsoft Office\root\Office16\EXCEL.EXE");
        assert!(excel.contains(&app_id_hash("Microsoft.Office.EXCEL.EXE.15")));

        let vscode =
            candidate_hashes(r"C:\Users\dev\AppData\Local\Programs\Microsoft VS Code\Code.exe");
        assert!(vscode.contains(&app_id_hash("Microsoft.VisualStudioCode")));
    }

    #[test]
    fn classify_custom_category_maps_pinned_recent_and_tasks() {
        let solution = JumpItem {
            title: "MyApp.sln".to_string(),
            target: r"C:\src\MyApp\MyApp.sln".to_string(),
            args: String::new(),
            working_dir: String::new(),
        };
        let command = JumpItem {
            title: "New Incognito Window".to_string(),
            target: r"C:\Program Files\Google\Chrome\Application\chrome.exe".to_string(),
            args: "--incognito".to_string(),
            working_dir: String::new(),
        };

        assert_eq!(
            classify_custom_category("Pinned", &solution),
            CustomCategoryKind::Pinned
        );
        assert_eq!(
            classify_custom_category("Fijados", &solution),
            CustomCategoryKind::Pinned
        );
        assert_eq!(
            classify_custom_category("Recent", &solution),
            CustomCategoryKind::Recent
        );
        assert_eq!(
            classify_custom_category("Recientes", &solution),
            CustomCategoryKind::Recent
        );
        assert_eq!(
            classify_custom_category("Projects", &solution),
            CustomCategoryKind::Recent
        );
        assert_eq!(
            classify_custom_category("Quick Actions", &command),
            CustomCategoryKind::Tasks
        );
    }

    #[test]
    fn is_valid_local_or_virtual_accepts_unc_uris_and_relative_tasks() {
        assert!(is_valid_local_or_virtual(r"\\fileserver\share\budget.xlsx"));
        assert!(is_valid_local_or_virtual("https://example.com"));
        assert!(is_valid_local_or_virtual("devenv.exe"));
        assert!(!is_valid_local_or_virtual(""));
    }
}
