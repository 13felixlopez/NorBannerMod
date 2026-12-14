//! Bounded loading of the dashboard mascot's local or HTTPS image.

use std::{fs, path::Path};

use norbanner_shell::icons::IconImage;
use windows::{
    Win32::{
        Networking::WinHttp::{
            INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
            WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle,
            WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
            WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
            WinHttpSetTimeouts,
        },
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
    },
    core::{HSTRING, PCWSTR, w},
};

const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_FRAMES: u32 = 48;

/// Load a local still/GIF or an HTTPS URL, decoding a small, bounded set of
/// frames. Invalid or inaccessible custom sources return `None` so the
/// caller can keep the bundled mascot visible.
pub fn load(source: &str) -> Option<Vec<IconImage>> {
    let apartment = Apartment::new()?;
    let bytes = if source.is_empty() {
        include_bytes!("../../../../assets/bongocat.gif").to_vec()
    } else if source.starts_with("https://") {
        download(source)?
    } else {
        let path = Path::new(source);
        let metadata = fs::metadata(path).ok()?;
        if !metadata.is_file() || metadata.len() as usize > MAX_BYTES {
            return None;
        }
        fs::read(path).ok()?
    };
    let frames = norbanner_shell::imagery::decode_frames(&bytes, 240, 40_000_000, MAX_FRAMES);
    drop(apartment);
    frames
}

struct Apartment(bool);

impl Apartment {
    fn new() -> Option<Self> {
        // A worker thread should be free to own its MTA. If it is already
        // initialized in another mode, decoding cannot safely proceed here.
        // SAFETY: This worker balances only a successful initialization.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .map(|| Self(true))
            .ok()
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: Balanced with `CoInitializeEx` above.
            unsafe { CoUninitialize() };
        }
    }
}

struct Handle(*mut core::ffi::c_void);

impl Handle {
    fn new(raw: *mut core::ffi::c_void) -> Option<Self> {
        (!raw.is_null()).then_some(Self(raw))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: This handle is owned here and is closed exactly once.
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

fn download(url: &str) -> Option<Vec<u8>> {
    let rest = url.strip_prefix("https://")?;
    let (host, suffix) = rest.split_once('/')?;
    if host.is_empty()
        || host.len() > 253
        || host.contains('@')
        || host.contains(':')
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        || suffix.contains('#')
    {
        return None;
    }
    let host = HSTRING::from(host);
    let path = HSTRING::from(format!("/{suffix}"));
    // SAFETY: WinHTTP handles are RAII-owned; all strings and read buffers
    // remain alive for their calls. A strict body limit prevents large files.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("Norbanner Dashboard Mascot"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 6000, 6000, 8000, 12_000).ok()?;
        let connection = Handle::new(WinHttpConnect(
            session.0,
            &host,
            INTERNET_DEFAULT_HTTPS_PORT,
            0,
        ))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            &path,
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).ok()?;
        let mut status = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &raw mut size,
            std::ptr::null_mut(),
        )
        .ok()?;
        if status != 200 {
            return None;
        }
        let mut bytes = Vec::new();
        loop {
            let mut available = 0u32;
            WinHttpQueryDataAvailable(request.0, &raw mut available).ok()?;
            if available == 0 {
                break;
            }
            let start = bytes.len();
            if start + available as usize > MAX_BYTES {
                return None;
            }
            bytes.resize(start + available as usize, 0);
            let mut read = 0u32;
            WinHttpReadData(
                request.0,
                bytes[start..].as_mut_ptr().cast(),
                available,
                &raw mut read,
            )
            .ok()?;
            bytes.truncate(start + read as usize);
        }
        Some(bytes)
    }
}
