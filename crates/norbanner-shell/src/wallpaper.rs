//! The desktop wallpaper: which one is set, its colours (the shell's
//! Material You source) and changing it from the launcher's switcher.

use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

use windows::{
    Win32::{
        System::Com::{CLSCTX_ALL, CoCreateInstance},
        UI::{
            Shell::{DesktopWallpaper, IDesktopWallpaper},
            WindowsAndMessaging::{
                SPI_GETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
            },
        },
    },
    core::{HSTRING, PCWSTR},
};

use crate::icons::IconImage;

const MAX_FILE: u64 = 64 * 1024 * 1024;
const IMAGE_EXTENSIONS: [&str; 7] = ["jpg", "jpeg", "png", "bmp", "webp", "jxr", "gif"];

/// The wallpaper file of the primary desktop, if it is an image file.
#[must_use]
pub fn current() -> Option<PathBuf> {
    let mut buffer = [0u16; 1024];
    // SAFETY: The buffer is valid for its length in characters.
    unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buffer.len() as u32,
            Some(buffer.as_mut_ptr().cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()?;
    }
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    let path = PathBuf::from(String::from_utf16_lossy(&buffer[..len]));
    path.is_file().then_some(path)
}

fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| IMAGE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// The wallpaper Wallpaper Engine shows, when it runs: its file for an image
/// wallpaper, or the project's preview for a scene or a video (which cannot
/// be decoded here). It is what the user sees, so it is the better colour
/// source than the static wallpaper behind it.
#[must_use]
pub fn engine() -> Option<PathBuf> {
    let dir = engine_folder()?;
    let config: serde_json::Value =
        serde_json::from_slice(&read_limited(&dir.join("config.json"))?).ok()?;
    engine_current(&config)
}

/// Wallpaper Engine's folder, from its running program.
pub fn engine_folder() -> Option<PathBuf> {
    ["wallpaper64.exe", "wallpaper32.exe"]
        .into_iter()
        .find_map(process_path)?
        .parent()
        .map(Path::to_path_buf)
}

/// Whether Wallpaper Engine runs: it owns the visible wallpaper then, and
/// the desktop behind it must be left alone.
#[must_use]
pub fn engine_running() -> bool {
    engine_folder().is_some()
}

/// The current wallpaper in Wallpaper Engine's config, as a file that can be
/// decoded here.
fn engine_current(config: &serde_json::Value) -> Option<PathBuf> {
    // The file is per user: `<user>/general/wallpaperconfig/…`.
    let users = config.as_object()?;
    let me = std::env::var("USERNAME").unwrap_or_default();
    let general = users
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(&me))
        .or_else(|| users.iter().next())
        .and_then(|(_, user)| user.get("general"))?;
    let selected = general
        .get("wallpaperconfig")?
        .get("selectedwallpapers")?
        .as_object()?;
    // One wallpaper per monitor; the shell has a single colour scheme, so
    // the main monitor decides it, or the first one with a wallpaper.
    let file = PathBuf::from(
        selected
            .get("Monitor0")
            .and_then(|monitor| monitor.get("file"))
            .or_else(|| selected.values().find_map(|monitor| monitor.get("file")))?
            .as_str()?,
    );
    if is_image(&file) && file.is_file() {
        return Some(file);
    }
    // A scene (`.pkg`) or a video has no image to decode: its project's
    // preview is what the folder shows in Wallpaper Engine's browser.
    let folder = file.parent()?;
    ["preview.jpg", "preview.png", "preview.gif", "preview.webp"]
        .into_iter()
        .map(|name| folder.join(name))
        .find(|path| path.is_file())
}

/// The full path of the running program `name`, if there is one.
fn process_path(name: &str) -> Option<PathBuf> {
    use windows::{
        Win32::{
            Foundation::CloseHandle,
            System::{
                Diagnostics::ToolHelp::{
                    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                    TH32CS_SNAPPROCESS,
                },
                Threading::{
                    OpenProcess, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION,
                    QueryFullProcessImageNameW,
                },
            },
        },
        core::PWSTR,
    };
    // SAFETY: The snapshot and the process handle are closed before returning;
    // the buffer is sized by the API.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = None;
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let end = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                if String::from_utf16_lossy(&entry.szExeFile[..end]).eq_ignore_ascii_case(name) {
                    if let Ok(process) = OpenProcess(
                        PROCESS_QUERY_LIMITED_INFORMATION,
                        false,
                        entry.th32ProcessID,
                    ) {
                        let mut buffer = [0u16; 1024];
                        let mut len = buffer.len() as u32;
                        if QueryFullProcessImageNameW(
                            process,
                            PROCESS_NAME_FORMAT(0),
                            PWSTR(buffer.as_mut_ptr()),
                            &mut len,
                        )
                        .is_ok()
                        {
                            found = Some(PathBuf::from(String::from_utf16_lossy(
                                &buffer[..len as usize],
                            )));
                        }
                        let _ = CloseHandle(process);
                    }
                    break;
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
        found
    }
}

fn read_limited(path: &Path) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    if file.metadata().ok()?.len() > MAX_FILE {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE + 1).read_to_end(&mut bytes).ok()?;
    // The file may grow after metadata() above; enforce the limit on the
    // bytes actually read as well.
    (bytes.len() as u64 <= MAX_FILE).then_some(bytes)
}

/// The image scaled to fit `side`×`side`. Requires COM on the thread.
#[must_use]
pub fn thumbnail(path: &Path, side: u32) -> Option<IconImage> {
    crate::imagery::decode(&read_limited(path)?, side, 200_000_000)
}

/// The image scaled to fit `side`×`side` (up to 8192), for showing it full
/// screen. Requires COM on the thread.
#[must_use]
pub fn full(path: &Path, side: u32) -> Option<IconImage> {
    crate::imagery::decode_large(&read_limited(path)?, side, 200_000_000)
}

/// The image's pixels as 0xRRGGBB, scaled to fit 128×128, for picking the
/// Material You source colour. Requires COM on the thread.
#[must_use]
pub fn pixels(path: &Path) -> Option<Vec<u32>> {
    thumbnail(path, 128).map(|image| pixels_of(&image))
}

/// The image's pixels as 0xRRGGBB, unscaling premultiplied alpha.
#[must_use]
pub fn pixels_of(image: &IconImage) -> Vec<u32> {
    image
        .bgra
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[3] > 0)
        .map(|px| {
            // Undo premultiplication for partly transparent images.
            let a = u32::from(px[3]);
            let un = |c: u8| (u32::from(c) * 255 / a).min(255);
            (un(px[2]) << 16) | (un(px[1]) << 8) | un(px[0])
        })
        .collect()
}

/// The screen's picture of `rect` (screen pixels) as it is, every pixel.
#[must_use]
pub fn snapshot(rect: windows::Win32::Foundation::RECT) -> Option<IconImage> {
    let side = (rect.right - rect.left).max(rect.bottom - rect.top);
    capture(rect, u32::try_from(side).ok()?)
}

/// The screen's picture of `rect` (screen pixels), scaled to `side`×`side`:
/// colours that match what is shown when a wallpaper program draws its own
/// wallpaper instead of setting Windows'.
#[must_use]
pub fn capture(rect: windows::Win32::Foundation::RECT, side: u32) -> Option<IconImage> {
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CAPTUREBLT, CreateCompatibleDC, CreateDIBSection,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HALFTONE, HGDIOBJ, ReleaseDC, SRCCOPY,
        SelectObject, SetStretchBltMode, StretchBlt,
    };
    let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
    if w <= 0 || h <= 0 || side == 0 {
        return None;
    }
    // Keep the screen's aspect: the glass draws the image over the whole
    // rect, so a square capture would be stretched and shifted there.
    let scale = side as f64 / w.max(h) as f64;
    let dw = ((w as f64) * scale).round().max(1.0) as i32;
    let dh = ((h as f64) * scale).round().max(1.0) as i32;
    // SAFETY: every GDI object made here is released before returning, and
    // the pixels are copied out of the DIB section while it is alive.
    unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: dw,
                // Negative: rows top to bottom.
                biHeight: -dh,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let section = CreateDIBSection(
            Some(screen),
            &raw const info,
            DIB_RGB_COLORS,
            &raw mut bits,
            None,
            0,
        );
        let mut image = None;
        if let Ok(section) = section
            && !bits.is_null()
        {
            let old = SelectObject(memory, HGDIOBJ(section.0));
            SetStretchBltMode(memory, HALFTONE);
            if StretchBlt(
                memory,
                0,
                0,
                dw,
                dh,
                Some(screen),
                rect.left,
                rect.top,
                w,
                h,
                SRCCOPY | CAPTUREBLT,
            )
            .as_bool()
            {
                let len = (dw * dh * 4) as usize;
                let mut bgra = std::slice::from_raw_parts(bits.cast::<u8>(), len).to_vec();
                // GDI leaves alpha undefined; the screen is opaque.
                for px in bgra.as_chunks_mut::<4>().0 {
                    px[3] = 255;
                }
                image = Some(IconImage {
                    width: dw as u32,
                    height: dh as u32,
                    bgra,
                });
            }
            SelectObject(memory, old);
            let _ = DeleteObject(HGDIOBJ(section.0));
        }
        let _ = DeleteDC(memory);
        let _ = ReleaseDC(None, screen);
        image
    }
}

/// Sets `path` as the wallpaper of every monitor. Requires COM.
pub fn set(path: &Path) -> windows::core::Result<()> {
    // SAFETY: Documented shell object; the path outlives the call.
    unsafe {
        let desktop: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
        desktop.SetWallpaper(PCWSTR::null(), &HSTRING::from(path.as_os_str()))
    }
}

/// The folder the switcher lists: `configured`, or `Pictures\Wallpapers`,
/// or `Pictures`.
#[must_use]
pub fn folder(configured: &str) -> Option<PathBuf> {
    if !configured.trim().is_empty() {
        let path = PathBuf::from(configured.trim());
        return path.is_dir().then_some(path);
    }
    let pictures = PathBuf::from(std::env::var_os("USERPROFILE")?).join("Pictures");
    let wallpapers = pictures.join("Wallpapers");
    if wallpapers.is_dir() {
        Some(wallpapers)
    } else {
        pictures.is_dir().then_some(pictures)
    }
}

/// Image files directly inside `folder`, sorted by name.
#[must_use]
pub fn list(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut images: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| is_image(path))
        .collect();
    images.sort();
    images
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engine_wallpaper_prefers_a_decodable_file() -> std::io::Result<()> {
        let dir = std::env::temp_dir().join(format!("norbanner-we-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let result = (|| -> std::io::Result<()> {
            let config = |file: &Path| {
                serde_json::json!({
                    "someone": {
                        "general": {
                            "wallpaperconfig": {
                                "selectedwallpapers": { "Monitor0": { "file": file.to_string_lossy() } }
                            }
                        }
                    }
                })
            };
            // An image wallpaper is used as it is.
            let image = dir.join("wallpaper.png");
            std::fs::write(&image, b"png")?;
            assert_eq!(engine_current(&config(&image)), Some(image.clone()));
            // A scene has no image: its project's preview is used.
            let scene = dir.join("scene.pkg");
            let preview = dir.join("preview.jpg");
            std::fs::write(&scene, b"pkg")?;
            std::fs::write(&preview, b"jpg")?;
            assert_eq!(engine_current(&config(&scene)), Some(preview.clone()));
            // Nothing to decode: nothing.
            std::fs::remove_file(&preview)?;
            assert_eq!(engine_current(&config(&scene)), None);
            Ok(())
        })();
        let _ = std::fs::remove_dir_all(&dir);
        result
    }
}
