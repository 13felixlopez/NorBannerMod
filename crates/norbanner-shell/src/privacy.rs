//! Active camera and microphone privacy indicators.
//!
//! Scans the Windows CapabilityAccessManager `ConsentStore` registry keys to
//! identify which packaged and non-packaged applications are currently using
//! the webcam or microphone.

use windows::{
    Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_QWORD, RegCloseKey, RegEnumKeyExW,
        RegGetValueW, RegOpenKeyExW,
    },
    core::{HSTRING, PCWSTR, PWSTR, w},
};

const WEBCAM_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\webcam";
const MIC_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";

/// Applications currently using the system camera and microphone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrivacyState {
    pub camera_apps: Vec<String>,
    pub mic_apps: Vec<String>,
}

impl PrivacyState {
    /// Returns `true` if at least one app is actively using the camera or
    /// microphone.
    #[must_use]
    pub fn any_active(&self) -> bool {
        !self.camera_apps.is_empty() || !self.mic_apps.is_empty()
    }
}

/// Scans the Windows `ConsentStore` for apps actively using the camera or
/// microphone (`LastUsedTimeStart > 0` and `LastUsedTimeStop == 0`).
#[must_use]
pub fn active() -> PrivacyState {
    PrivacyState {
        camera_apps: active_apps_for(WEBCAM_KEY),
        mic_apps: active_apps_for(MIC_KEY),
    }
}

fn active_apps_for(base_path: &str) -> Vec<String> {
    let mut apps = Vec::new();
    collect_active_subkeys(base_path, true, &mut apps);
    collect_active_subkeys(&format!(r"{base_path}\NonPackaged"), false, &mut apps);
    apps
}

fn collect_active_subkeys(path: &str, skip_non_packaged: bool, out: &mut Vec<String>) {
    let mut key = HKEY::default();
    let subkey = HSTRING::from(path);
    // SAFETY: Read-only enumeration of `HKCU` registry subkeys; `key` is
    // closed before returning.
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, &subkey, None, KEY_READ, &mut key).is_err() {
            return;
        }

        let mut index = 0u32;
        loop {
            let mut name_buf = [0u16; 512];
            let mut name_len = name_buf.len() as u32;
            if RegEnumKeyExW(
                key,
                index,
                Some(PWSTR(name_buf.as_mut_ptr())),
                &mut name_len,
                None,
                None,
                None,
                None,
            )
            .is_err()
            {
                break;
            }
            index += 1;

            let raw_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            if skip_non_packaged && raw_name.eq_ignore_ascii_case("NonPackaged") {
                continue;
            }

            let subkey_ptr = PCWSTR(name_buf.as_ptr());
            let start = read_qword(key, subkey_ptr, w!("LastUsedTimeStart"));
            let stop = read_qword(key, subkey_ptr, w!("LastUsedTimeStop"));

            if start.is_some_and(|t| t > 0) && stop == Some(0) {
                let cleaned = clean_app_name(&raw_name);
                if !cleaned.is_empty()
                    && !out
                        .iter()
                        .any(|existing| existing.eq_ignore_ascii_case(&cleaned))
                {
                    out.push(cleaned);
                }
            }
        }

        let _ = RegCloseKey(key);
    }
}

/// SAFETY: Caller must pass a valid open `parent` `HKEY` and valid
/// null-terminated `subkey` and `value` `PCWSTR` pointers.
unsafe fn read_qword(parent: HKEY, subkey: PCWSTR, value: PCWSTR) -> Option<u64> {
    let mut result = 0u64;
    let mut size = size_of::<u64>() as u32;
    // SAFETY: Caller guarantees `parent`, `subkey`, and `value` are valid;
    // `result` and `size` describe an 8-byte writable output buffer.
    let status = unsafe {
        RegGetValueW(
            parent,
            subkey,
            value,
            RRF_RT_REG_QWORD,
            None,
            Some((&raw mut result).cast()),
            Some(&mut size),
        )
    };
    status.is_ok().then_some(result)
}

/// Formats a raw `ConsentStore` subkey name into a concise human-readable app
/// name.
///
/// Examples:
/// - `C:#Program Files#obs-studio#bin#64bit#obs64.exe` -> `obs64`
/// - `Microsoft.WindowsCamera_8wekyb3d8bbwe` -> `WindowsCamera`
#[must_use]
pub fn clean_app_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    // NonPackaged entries encode file paths with `#` (or path separators) and
    // typically end in `.exe`.
    let looks_like_path = trimmed.contains('#')
        || trimmed.contains('\\')
        || trimmed.contains('/')
        || ends_with_exe(trimmed);

    if looks_like_path {
        let file_name = trimmed
            .rsplit(['#', '\\', '/'])
            .find(|segment| !segment.is_empty())
            .unwrap_or(trimmed);
        return strip_exe_suffix(file_name).to_owned();
    }

    // Packaged entries use PackageFamilyName (`Publisher.AppName_publisherId`).
    let without_publisher = trimmed
        .rsplit_once('_')
        .map_or(trimmed, |(prefix, _)| prefix);
    let short_name = without_publisher
        .rsplit('.')
        .find(|segment| !segment.is_empty())
        .unwrap_or(without_publisher);
    short_name.to_owned()
}

fn ends_with_exe(name: &str) -> bool {
    name.len() >= 4 && name[name.len() - 4..].eq_ignore_ascii_case(".exe")
}

fn strip_exe_suffix(name: &str) -> &str {
    if ends_with_exe(name) {
        &name[..name.len() - 4]
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_app_name_extracts_non_packaged_exe_stem() {
        assert_eq!(
            clean_app_name("C:#Program Files#obs-studio#bin#64bit#obs64.exe"),
            "obs64"
        );
    }

    #[test]
    fn clean_app_name_handles_uppercase_exe_extension() {
        assert_eq!(
            clean_app_name(r"C:\Users\User\AppData\Local\Discord\Discord.EXE"),
            "Discord"
        );
    }

    #[test]
    fn clean_app_name_extracts_packaged_app_short_name() {
        assert_eq!(
            clean_app_name("Microsoft.WindowsCamera_8wekyb3d8bbwe"),
            "WindowsCamera"
        );
    }

    #[test]
    fn clean_app_name_extracts_third_party_packaged_app_name() {
        assert_eq!(
            clean_app_name("5319275A.WhatsAppDesktop_cv1g1gvanyjgm"),
            "WhatsAppDesktop"
        );
    }

    #[test]
    fn clean_app_name_handles_plain_and_empty_inputs() {
        assert_eq!(clean_app_name("SimpleApp"), "SimpleApp");
        assert_eq!(clean_app_name("   "), "");
    }

    #[test]
    fn privacy_state_any_active_reflects_camera_or_mic_entries() {
        assert!(!PrivacyState::default().any_active());
        assert!(
            PrivacyState {
                camera_apps: vec!["obs64".to_owned()],
                mic_apps: Vec::new(),
            }
            .any_active()
        );
        assert!(
            PrivacyState {
                camera_apps: Vec::new(),
                mic_apps: vec!["Discord".to_owned()],
            }
            .any_active()
        );
    }
}
