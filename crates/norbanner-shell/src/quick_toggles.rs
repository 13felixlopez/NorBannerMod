//! Quick system toggles exposed in the shell quick-settings panel:
//!
//! - **Caffeine**: inhibits display and system idle sleep via
//!   `SetThreadExecutionState`.
//! - **Do Not Disturb**: reads and writes the global Windows toast setting.
//! - **Night Light**: reads and toggles the Windows CloudStore
//!   `bluelightreductionstate` binary blob.
//! - **Airplane Mode**: reads `SystemRadioState` and opens Windows Settings
//!   for toggling the system radio state.

use std::sync::atomic::{AtomicBool, Ordering};

use windows::{
    Win32::{
        System::{
            Power::{
                ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
            },
            Registry::{
                HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_SET_VALUE, REG_BINARY, REG_DWORD,
                REG_OPTION_NON_VOLATILE, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RegCloseKey,
                RegCreateKeyExW, RegGetValueW, RegSetValueExW,
            },
        },
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::{PCWSTR, w},
};

const DND_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings");
const DND_VALUE: PCWSTR = w!("NOC_GLOBAL_SETTING_TOASTS_ENABLED");

const NIGHT_LIGHT_KEY: PCWSTR = w!(
    r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate"
);
const NIGHT_LIGHT_VALUE: PCWSTR = w!("Data");

const AIRPLANE_SUBKEY: PCWSTR =
    w!(r"SYSTEM\CurrentControlSet\Control\RadioManagement\SystemRadioState");
const RADIO_MANAGEMENT_KEY: PCWSTR = w!(r"SYSTEM\CurrentControlSet\Control\RadioManagement");
const AIRPLANE_VALUE: PCWSTR = w!("SystemRadioState");
const AIRPLANE_SETTINGS_URI: PCWSTR = w!("ms-settings:network-airplanemode");
const NIGHT_LIGHT_SETTINGS_URI: PCWSTR = w!("ms-settings:nightlight");

/// Minimum length of a Windows 10/11 Night Light CloudStore `Data` blob
/// containing the timestamp bytes (`10..15`), payload length byte (`18`),
/// CloudStore header signature (`19..23`), and enabled marker position
/// (`23..25`).
const NIGHT_LIGHT_MIN_LEN: usize = 25;
const NIGHT_LIGHT_TIMESTAMP_START: usize = 10;
const NIGHT_LIGHT_TIMESTAMP_END: usize = 15;
const NIGHT_LIGHT_LEN_INDEX: usize = 18;
const NIGHT_LIGHT_MAGIC_START: usize = 19;
const NIGHT_LIGHT_MAGIC_END: usize = 23;
const NIGHT_LIGHT_MAGIC: [u8; 4] = [0x43, 0x42, 0x01, 0x00];
const NIGHT_LIGHT_MARKER_INDEX: usize = 23;
const NIGHT_LIGHT_ON_MARKER: [u8; 2] = [0x10, 0x00];

static CAFFEINE_ENABLED: AtomicBool = AtomicBool::new(false);

/// Returns whether Caffeine (display/system idle inhibit) is currently active
/// for this process.
#[must_use]
pub fn caffeine_enabled() -> bool {
    CAFFEINE_ENABLED.load(Ordering::Relaxed)
}

/// Enables or disables Caffeine (display and system idle inhibit) for the
/// calling thread using `SetThreadExecutionState`.
///
/// Returns `true` if Windows accepted the new execution state.
#[must_use]
pub fn set_caffeine(on: bool) -> bool {
    let flags = if on {
        ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED
    } else {
        ES_CONTINUOUS
    };
    // SAFETY: `SetThreadExecutionState` is a thread-safe Win32 call that only
    // updates the calling thread's idle-inhibit flags and returns the previous
    // state (or 0 on failure).
    let prev = unsafe { SetThreadExecutionState(flags) };
    if prev.0 != 0 {
        CAFFEINE_ENABLED.store(on, Ordering::Relaxed);
        true
    } else {
        false
    }
}

/// Returns `true` when Windows Do Not Disturb (global toast suppression) is
/// enabled (`NOC_GLOBAL_SETTING_TOASTS_ENABLED == 0`).
///
/// A missing value or a non-zero value is treated as off (`false`).
#[must_use]
pub fn dnd_enabled() -> bool {
    read_dword(HKEY_CURRENT_USER, DND_KEY, DND_VALUE) == Some(0)
}

/// Enables (`on == true`, writes `0`) or disables (`on == false`, writes `1`)
/// Windows global toast notifications in the current user's registry.
#[must_use]
pub fn set_dnd(on: bool) -> bool {
    let dword = u32::from(!on).to_le_bytes();
    let mut key = HKEY::default();
    // SAFETY: `key` is initialized by `RegCreateKeyExW` on success and closed
    // before returning; `dword` lives for the duration of `RegSetValueExW`.
    unsafe {
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            DND_KEY,
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        )
        .is_err()
        {
            return false;
        }
        let status = RegSetValueExW(key, DND_VALUE, None, REG_DWORD, Some(&dword));
        let _ = RegCloseKey(key);
        status.is_ok()
    }
}

/// Returns whether Windows Night Light is currently enabled according to the
/// CloudStore `bluelightreductionstate` registry blob, or `None` if the value
/// is missing or unrecognized.
#[must_use]
pub fn night_light_enabled() -> Option<bool> {
    let data = read_night_light_blob()?;
    is_night_light_blob_on(&data)
}

/// Enables or disables Windows Night Light by updating the CloudStore
/// `bluelightreductionstate` registry blob.
///
/// Returns `true` if the blob was updated and written back to the registry.
#[must_use]
pub fn set_night_light(on: bool) -> bool {
    let Some(current) = read_night_light_blob() else {
        return false;
    };
    let Some(updated) = toggle_night_light_blob(&current, on) else {
        return false;
    };
    write_night_light_blob(&updated)
}

/// Opens the Windows Settings Night Light page via `ShellExecuteW`.
pub fn open_night_light_settings() {
    open_settings_uri(NIGHT_LIGHT_SETTINGS_URI);
}

/// Inspects a Windows Night Light CloudStore `Data` blob and returns whether
/// Night Light is enabled (`Some(true)`), disabled (`Some(false)`), or
/// unparseable (`None`).
#[must_use]
pub fn is_night_light_blob_on(data: &[u8]) -> Option<bool> {
    if data.len() < NIGHT_LIGHT_MIN_LEN
        || data[NIGHT_LIGHT_MAGIC_START..NIGHT_LIGHT_MAGIC_END] != NIGHT_LIGHT_MAGIC
    {
        return None;
    }
    let marker = &data[NIGHT_LIGHT_MARKER_INDEX..NIGHT_LIGHT_MARKER_INDEX + 2];
    Some(marker == NIGHT_LIGHT_ON_MARKER)
}

/// Returns an updated Windows Night Light CloudStore `Data` blob with Night
/// Light toggled to `on`, advancing the embedded CloudStore timestamp bytes
/// and inserting or removing the `[0x10, 0x00]` enabled marker.
///
/// Returns `None` if `data` is too short to be a valid Night Light blob.
#[must_use]
pub fn toggle_night_light_blob(data: &[u8], on: bool) -> Option<Vec<u8>> {
    let currently_on = is_night_light_blob_on(data)?;
    if currently_on == on {
        return Some(data.to_vec());
    }

    let mut out = if on {
        let mut buf = Vec::with_capacity(data.len() + 2);
        buf.extend_from_slice(&data[..NIGHT_LIGHT_MARKER_INDEX]);
        buf.extend_from_slice(&NIGHT_LIGHT_ON_MARKER);
        buf.extend_from_slice(&data[NIGHT_LIGHT_MARKER_INDEX..]);
        buf[NIGHT_LIGHT_LEN_INDEX] = buf[NIGHT_LIGHT_LEN_INDEX].saturating_add(2);
        buf
    } else {
        let mut buf = Vec::with_capacity(data.len() - 2);
        buf.extend_from_slice(&data[..NIGHT_LIGHT_MARKER_INDEX]);
        buf.extend_from_slice(&data[NIGHT_LIGHT_MARKER_INDEX + 2..]);
        buf[NIGHT_LIGHT_LEN_INDEX] = buf[NIGHT_LIGHT_LEN_INDEX].saturating_sub(2);
        buf
    };

    increment_timestamp(&mut out[NIGHT_LIGHT_TIMESTAMP_START..NIGHT_LIGHT_TIMESTAMP_END]);
    Some(out)
}

fn increment_timestamp(bytes: &mut [u8]) {
    for byte in bytes {
        if *byte != u8::MAX {
            *byte += 1;
            break;
        }
        *byte = 0;
    }
}

fn read_night_light_blob() -> Option<Vec<u8>> {
    let mut size = 0u32;
    // SAFETY: Passing `None` for the data pointer queries the required buffer
    // size in bytes without writing any memory.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            NIGHT_LIGHT_KEY,
            NIGHT_LIGHT_VALUE,
            RRF_RT_REG_BINARY,
            None,
            None,
            Some(&mut size),
        )
    };
    if status.is_err() || size == 0 {
        return None;
    }

    let mut buffer = vec![0u8; size as usize];
    // SAFETY: `buffer` has `size` writable bytes and remains live for the call.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            NIGHT_LIGHT_KEY,
            NIGHT_LIGHT_VALUE,
            RRF_RT_REG_BINARY,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if status.is_err() {
        return None;
    }
    buffer.truncate(size as usize);
    Some(buffer)
}

fn write_night_light_blob(data: &[u8]) -> bool {
    let mut key = HKEY::default();
    // SAFETY: `key` is opened/created with write access and closed before
    // returning; `data` lives for the duration of `RegSetValueExW`.
    unsafe {
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            NIGHT_LIGHT_KEY,
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        )
        .is_err()
        {
            return false;
        }
        let status = RegSetValueExW(key, NIGHT_LIGHT_VALUE, None, REG_BINARY, Some(data));
        let _ = RegCloseKey(key);
        status.is_ok()
    }
}

/// Returns `true` when Windows Airplane Mode is enabled according to
/// `HKLM\SYSTEM\CurrentControlSet\Control\RadioManagement\SystemRadioState`.
#[must_use]
pub fn airplane_mode_enabled() -> bool {
    // Windows stores the flag as the `(Default)` REG_DWORD value of the
    // `SystemRadioState` subkey; also check it as a named value under
    // `RadioManagement` as a fallback.
    read_dword(HKEY_LOCAL_MACHINE, AIRPLANE_SUBKEY, PCWSTR::null())
        .or_else(|| read_dword(HKEY_LOCAL_MACHINE, RADIO_MANAGEMENT_KEY, AIRPLANE_VALUE))
        == Some(1)
}

/// Opens the Windows Settings Airplane Mode page via `ShellExecuteW`.
pub fn open_airplane_settings() {
    open_settings_uri(AIRPLANE_SETTINGS_URI);
}

fn open_settings_uri(uri: PCWSTR) {
    // SAFETY: All `PCWSTR` arguments are static null-terminated UTF-16 literals
    // that remain valid for the duration of `ShellExecuteW`.
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            uri,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

fn read_dword(root: HKEY, subkey: PCWSTR, value_name: PCWSTR) -> Option<u32> {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: `value` and `size` describe a valid 4-byte output buffer.
    let status = unsafe {
        RegGetValueW(
            root,
            subkey,
            value_name,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    status.is_ok().then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_off_blob() -> Vec<u8> {
        // Representative 41-byte Windows 10/11 Night Light OFF blob.
        vec![
            0x02, 0x00, 0x00, 0x00, 0x3A, 0x45, 0x7E, 0x12, 0xAB, 0x01, // 0..10 header
            0x01, 0x02, 0x03, 0x04, 0x05, // 10..15 timestamp
            0x00, 0x00, 0x00, // 15..18 padding
            0x13, // 18 payload length (19 when OFF)
            0x43, 0x42, 0x01, 0x00, // 19..23 CB\x01\x00
            0xD0, 0x0A, 0x02, 0xC6, 0x14, 0xA8, 0x91, 0xEC, 0xF7, 0xB8, 0x8F, 0x01, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, // 23..41 tail
        ]
    }

    #[test]
    fn is_night_light_blob_on_returns_none_for_short_buffer() {
        assert_eq!(is_night_light_blob_on(&[0u8; 24]), None);
    }

    #[test]
    fn is_night_light_blob_on_detects_off_blob() {
        let blob = sample_off_blob();
        assert_eq!(is_night_light_blob_on(&blob), Some(false));
    }

    #[test]
    fn toggle_night_light_blob_turns_off_blob_on_and_back_off() {
        let off = sample_off_blob();
        let Some(on) = toggle_night_light_blob(&off, true) else {
            panic!("expected valid ON blob");
        };
        assert_eq!(on.len(), off.len() + 2);
        assert_eq!(on[NIGHT_LIGHT_LEN_INDEX], 0x15);
        assert_eq!(
            &on[NIGHT_LIGHT_MARKER_INDEX..NIGHT_LIGHT_MARKER_INDEX + 2],
            &[0x10, 0x00]
        );
        assert_eq!(&on[25..], &off[23..]);
        assert_eq!(&on[10..15], &[0x02, 0x02, 0x03, 0x04, 0x05]);
        assert_eq!(is_night_light_blob_on(&on), Some(true));

        let Some(back_off) = toggle_night_light_blob(&on, false) else {
            panic!("expected valid OFF blob");
        };
        assert_eq!(back_off.len(), off.len());
        assert_eq!(back_off[NIGHT_LIGHT_LEN_INDEX], 0x13);
        assert_eq!(&back_off[23..], &off[23..]);
        assert_eq!(&back_off[10..15], &[0x03, 0x02, 0x03, 0x04, 0x05]);
        assert_eq!(is_night_light_blob_on(&back_off), Some(false));
    }

    #[test]
    fn toggle_night_light_blob_is_idempotent_when_state_already_matches() {
        let off = sample_off_blob();
        assert_eq!(toggle_night_light_blob(&off, false), Some(off.clone()));

        let Some(on) = toggle_night_light_blob(&off, true) else {
            panic!("expected valid ON blob");
        };
        assert_eq!(toggle_night_light_blob(&on, true), Some(on));
    }

    #[test]
    fn toggle_night_light_blob_carries_timestamp_overflow() {
        let mut off = sample_off_blob();
        off[10..15].copy_from_slice(&[0xFF, 0xFF, 0x05, 0x00, 0x00]);
        let Some(on) = toggle_night_light_blob(&off, true) else {
            panic!("expected valid ON blob");
        };
        assert_eq!(&on[10..15], &[0x00, 0x00, 0x06, 0x00, 0x00]);
    }

    #[test]
    fn toggle_night_light_blob_returns_none_for_short_buffer() {
        assert_eq!(toggle_night_light_blob(&[0u8; 10], true), None);
    }

    #[test]
    fn night_light_blob_rejects_unrecognized_magic_header() {
        let mut bad = sample_off_blob();
        bad[NIGHT_LIGHT_MAGIC_START] = 0x00;
        assert_eq!(is_night_light_blob_on(&bad), None);
        assert_eq!(toggle_night_light_blob(&bad, true), None);
    }
}
