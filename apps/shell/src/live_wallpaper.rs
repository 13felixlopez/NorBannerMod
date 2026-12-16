//! An animated wallpaper drawn behind the desktop's icons and widgets: a GIF
//! (its frames decoded once with WIC, in the background) or a video (played
//! by Media Foundation's media engine on the shell's own GPU device, so
//! decoding is done by the graphics card and frames never touch the CPU).
//!
//! Wallpaper Engine always comes first: while it runs, nothing is played
//! here. Playing stops while windows cover every desktop.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

use norbanner_core::geom::Rect;
use norbanner_shell::icons::IconImage;
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{
            Direct2D::{
                Common::{D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT},
                D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_PROPERTIES1, ID2D1Bitmap1,
            },
            Direct3D11::{
                D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_TEXTURE2D_DESC,
                D3D11_USAGE_DEFAULT, ID3D11Multithread, ID3D11Texture2D,
            },
            Dxgi::{
                Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
                IDXGISurface,
            },
            Imaging::{
                CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapDecoder,
                IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom,
                WICDecodeMetadataCacheOnDemand,
            },
        },
        Media::MediaFoundation::{
            CLSID_MFMediaEngineClassFactory, IMFAttributes, IMFDXGIDeviceManager, IMFMediaEngine,
            IMFMediaEngineClassFactory, IMFMediaEngineNotify, IMFMediaEngineNotify_Impl,
            MF_MEDIA_ENGINE_CALLBACK, MF_MEDIA_ENGINE_DXGI_MANAGER,
            MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, MF_VERSION, MFCreateAttributes,
            MFCreateDXGIDeviceManager, MFSTARTUP_FULL, MFStartup,
        },
        System::Com::{
            CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance,
            CoInitializeEx,
        },
    },
    core::{BSTR, HSTRING, Interface, implement},
};

use crate::render::{Gpu, paint::Painter};

/// Files that play as a video wallpaper.
const VIDEO: [&str; 6] = ["mp4", "webm", "mkv", "mov", "wmv", "avi"];

/// Whether `path` can be an animated wallpaper (a GIF or a video).
pub fn playable(path: &str) -> bool {
    let ext = Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    ext == "gif" || VIDEO.contains(&ext.as_str())
}

/// GIF frames composed in full, with how long each shows.
type Frames = Arc<Vec<(IconImage, Duration)>>;

pub enum Live {
    Gif {
        path: PathBuf,
        /// Until the frames are decoded.
        pending: Option<mpsc::Receiver<Option<Frames>>>,
        frames: Option<Frames>,
        start: Instant,
        key: u64,
    },
    Video(Video),
}

impl Live {
    /// Starts playing `path`; `None` when it cannot be played.
    pub fn open(path: &str, gpu: &Gpu) -> Option<Self> {
        let path = PathBuf::from(path);
        if !path.is_file() {
            return None;
        }
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if ext == "gif" {
            let (tx, rx) = mpsc::channel();
            let file = path.clone();
            let _ = thread::Builder::new()
                .name("live-gif".into())
                .spawn(move || {
                    // SAFETY: COM for this worker thread only.
                    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                    let _ = tx.send(gif_frames(&file).map(Arc::new));
                });
            let key = crate::state::image_key(&path.to_string_lossy()) ^ 0x6c69_7665;
            return Some(Self::Gif {
                path,
                pending: Some(rx),
                frames: None,
                start: Instant::now(),
                key,
            });
        }
        if VIDEO.contains(&ext.as_str()) {
            return match Video::open(&path, gpu) {
                Ok(video) => Some(Self::Video(video)),
                Err(error) => {
                    norbanner_shell::log::line(&format!(
                        "live wallpaper: could not play {}: {error}",
                        path.display()
                    ));
                    None
                }
            };
        }
        None
    }

    /// The file it plays.
    pub fn path(&self) -> &Path {
        match self {
            Self::Gif { path, .. } => path,
            Self::Video(video) => &video.path,
        }
    }

    /// Pauses (covered desktops) or plays on.
    pub fn set_paused(&mut self, paused: bool) {
        if let Self::Video(video) = self {
            video.set_paused(paused);
        }
    }

    /// Whether it changes from frame to frame (it needs the animation timer).
    pub fn moving(&self) -> bool {
        match self {
            Self::Gif {
                frames, pending, ..
            } => pending.is_some() || frames.as_ref().is_some_and(|f| f.len() > 1),
            Self::Video(video) => !video.paused,
        }
    }

    /// Before drawing the desktops: the GIF's frames once decoded, the
    /// video's newest frame copied to its texture.
    pub fn advance(&mut self, gpu: &Gpu) {
        match self {
            Self::Gif {
                pending,
                frames,
                path,
                start,
                ..
            } => {
                if let Some(rx) = pending {
                    match rx.try_recv() {
                        Ok(decoded) => {
                            if decoded.is_none() {
                                norbanner_shell::log::line(&format!(
                                    "live wallpaper: could not read {}",
                                    path.display()
                                ));
                            }
                            *frames = decoded;
                            *pending = None;
                            *start = Instant::now();
                        }
                        Err(mpsc::TryRecvError::Disconnected) => *pending = None,
                        Err(mpsc::TryRecvError::Empty) => {}
                    }
                }
            }
            Self::Video(video) => video.advance(gpu),
        }
    }

    /// Draws the current frame covering `rect`.
    pub fn paint(&self, p: &mut Painter, rect: Rect, now: Instant) {
        match self {
            Self::Gif {
                frames: Some(frames),
                start,
                key,
                ..
            } => {
                let Some((n, image)) = frame_at(frames, now.saturating_duration_since(*start))
                else {
                    return;
                };
                p.image(key.wrapping_add(n as u64), image, rect, 0.0);
            }
            Self::Gif { .. } => {}
            Self::Video(video) => {
                if let Some(bitmap) = &video.bitmap {
                    p.bitmap_cover(bitmap, rect);
                }
            }
        }
    }

    /// Drops the GIF's frames from the picture cache.
    pub fn forget(&self) {
        if let Self::Gif {
            frames: Some(frames),
            key,
            ..
        } = self
        {
            for n in 0..frames.len() {
                crate::render::paint::forget_image(key.wrapping_add(n as u64));
            }
        }
    }
}

/// The frame showing `elapsed` into the loop, and its place.
fn frame_at(frames: &[(IconImage, Duration)], elapsed: Duration) -> Option<(usize, &IconImage)> {
    let total: Duration = frames.iter().map(|(_, d)| *d).sum();
    if total.is_zero() {
        return frames.first().map(|(image, _)| (0, image));
    }
    let mut at = Duration::from_nanos((elapsed.as_nanos() % total.as_nanos()) as u64);
    for (n, (image, delay)) in frames.iter().enumerate() {
        if at < *delay {
            return Some((n, image));
        }
        at -= *delay;
    }
    frames.last().map(|(image, _)| (frames.len() - 1, image))
}

/// How long a GIF frame shows: browsers treat 0 and 1 hundredths as 10.
fn gif_delay(hundredths: u32) -> Duration {
    Duration::from_millis(u64::from(if hundredths <= 1 { 10 } else { hundredths }) * 10)
}

/// At most this much memory for a GIF's frames: past it, frames are left
/// out (the loop is cut short) rather than the whole file refused.
const GIF_BUDGET: usize = 384 * 1024 * 1024;

fn number(reader: &windows::Win32::Graphics::Imaging::IWICMetadataQueryReader, name: &str) -> u32 {
    use windows::Win32::System::{
        Com::StructuredStorage::{PROPVARIANT, PropVariantClear},
        Variant::{VT_I2, VT_I4, VT_UI1, VT_UI2, VT_UI4},
    };
    let mut value = PROPVARIANT::default();
    // SAFETY: Reads one value into a local PROPVARIANT, reads the member its
    // type names, then frees it.
    unsafe {
        if reader
            .GetMetadataByName(&HSTRING::from(name), &raw mut value)
            .is_err()
        {
            return 0;
        }
        let inner = &value.Anonymous.Anonymous;
        let number = match inner.vt {
            VT_UI1 => u32::from(inner.Anonymous.bVal),
            VT_UI2 => u32::from(inner.Anonymous.uiVal),
            VT_UI4 => inner.Anonymous.ulVal,
            VT_I2 => inner.Anonymous.iVal.max(0) as u32,
            VT_I4 => inner.Anonymous.lVal.max(0) as u32,
            _ => 0,
        };
        let _ = PropVariantClear(&raw mut value);
        number
    }
}

/// Every frame of a GIF, composed onto its canvas as browsers show it.
fn gif_frames(path: &Path) -> Option<Vec<(IconImage, Duration)>> {
    // SAFETY: WIC objects live for this function; pixel buffers are sized
    // for exactly the rects copied.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let decoder: IWICBitmapDecoder = factory
            .CreateDecoderFromFilename(
                &HSTRING::from(path.as_os_str()),
                None,
                windows::Win32::Foundation::GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .ok()?;
        let count = decoder.GetFrameCount().ok()?;
        let global = decoder.GetMetadataQueryReader().ok();
        let first = decoder.GetFrame(0).ok()?;
        let (mut fw, mut fh) = (0, 0);
        first.GetSize(&mut fw, &mut fh).ok()?;
        let (mut width, mut height) = global.as_ref().map_or((0, 0), |g| {
            (
                number(g, "/logscrdesc/Width"),
                number(g, "/logscrdesc/Height"),
            )
        });
        if width == 0 || height == 0 {
            (width, height) = (fw, fh);
        }
        if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 40_000_000 {
            return None;
        }
        let stride = width as usize * 4;
        let frame_bytes = stride * height as usize;
        let mut canvas = vec![0u8; frame_bytes];
        let mut frames = Vec::new();
        for index in 0..count {
            if (frames.len() + 1) * frame_bytes > GIF_BUDGET {
                break;
            }
            let Ok(frame) = decoder.GetFrame(index) else {
                break;
            };
            let reader = frame.GetMetadataQueryReader().ok();
            let read = |name: &str| reader.as_ref().map_or(0, |r| number(r, name));
            let (left, top) = (read("/imgdesc/Left"), read("/imgdesc/Top"));
            let delay = gif_delay(read("/grctlext/Delay"));
            let disposal = read("/grctlext/Disposal");
            let (mut w, mut h) = (0, 0);
            frame.GetSize(&mut w, &mut h).ok()?;
            let converter = factory.CreateFormatConverter().ok()?;
            converter
                .Initialize(
                    &frame,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .ok()?;
            let mut pixels = vec![0u8; w as usize * h as usize * 4];
            converter
                .CopyPixels(std::ptr::null(), w * 4, &mut pixels)
                .ok()?;
            let previous = (disposal == 3).then(|| canvas.clone());
            // The frame over the canvas: its transparent pixels let what is
            // under them show.
            for y in 0..h {
                let cy = top + y;
                if cy >= height {
                    break;
                }
                for x in 0..w {
                    let cx = left + x;
                    if cx >= width {
                        break;
                    }
                    let src = (y as usize * w as usize + x as usize) * 4;
                    if pixels[src + 3] == 0 {
                        continue;
                    }
                    let dst = cy as usize * stride + cx as usize * 4;
                    canvas[dst..dst + 4].copy_from_slice(&pixels[src..src + 4]);
                }
            }
            frames.push((
                IconImage {
                    width,
                    height,
                    bgra: canvas.clone(),
                },
                delay,
            ));
            match disposal {
                // Back to the background: the frame's rect cleared.
                2 => {
                    for y in top..(top + h).min(height) {
                        let from = y as usize * stride + left.min(width) as usize * 4;
                        let to = y as usize * stride + (left + w).min(width) as usize * 4;
                        canvas[from..to].fill(0);
                    }
                }
                // Back to what was there before the frame.
                3 => {
                    if let Some(previous) = previous {
                        canvas = previous;
                    }
                }
                _ => {}
            }
        }
        (!frames.is_empty()).then_some(frames)
    }
}

/// Media engine events are not needed: frames are asked for each tick.
#[implement(IMFMediaEngineNotify)]
struct Quiet;

impl IMFMediaEngineNotify_Impl for Quiet_Impl {
    fn EventNotify(&self, _event: u32, _param1: usize, _param2: u32) -> windows::core::Result<()> {
        Ok(())
    }
}

pub struct Video {
    path: PathBuf,
    engine: IMFMediaEngine,
    /// Kept alive with the engine.
    _manager: IMFDXGIDeviceManager,
    texture: Option<(ID3D11Texture2D, u32, u32)>,
    bitmap: Option<ID2D1Bitmap1>,
    last: i64,
    paused: bool,
}

impl Video {
    fn open(path: &Path, gpu: &Gpu) -> windows::core::Result<Self> {
        // SAFETY: Media Foundation set up on this (the UI, COM) thread; the
        // device manager and engine are kept in the returned value.
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
            // The media engine decodes on its own threads with our device.
            if let Ok(multithread) = gpu.ctx.cast::<ID3D11Multithread>() {
                let _ = multithread.SetMultithreadProtected(true);
            }
            let mut token = 0;
            let mut manager = None;
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            let manager = manager.ok_or_else(windows::core::Error::empty)?;
            manager.ResetDevice(&gpu.d3d, token)?;
            let mut attributes: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attributes, 3)?;
            let attributes = attributes.ok_or_else(windows::core::Error::empty)?;
            let notify: IMFMediaEngineNotify = Quiet.into();
            attributes.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
            attributes.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &manager)?;
            attributes.SetUINT32(
                &MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT,
                DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32,
            )?;
            let factory: IMFMediaEngineClassFactory =
                CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_ALL)?;
            let engine = factory.CreateInstance(0, &attributes)?;
            engine.SetMuted(true)?;
            engine.SetLoop(true)?;
            engine.SetAutoPlay(true)?;
            engine.SetSource(&BSTR::from(path.to_string_lossy().as_ref()))?;
            Ok(Self {
                path: path.to_path_buf(),
                engine,
                _manager: manager,
                texture: None,
                bitmap: None,
                last: -1,
                paused: false,
            })
        }
    }

    fn set_paused(&mut self, paused: bool) {
        if paused == self.paused {
            return;
        }
        self.paused = paused;
        // SAFETY: Plain calls on our engine.
        unsafe {
            let _ = if paused {
                self.engine.Pause()
            } else {
                self.engine.Play()
            };
        }
    }

    fn advance(&mut self, gpu: &Gpu) {
        if self.paused {
            return;
        }
        // SAFETY: The engine, device and textures are ours; the frame is
        // copied into a texture of exactly the video's size.
        unsafe {
            let Ok(time) = self.engine.OnVideoStreamTick() else {
                return;
            };
            if time == self.last && self.bitmap.is_some() {
                return;
            }
            let (mut w, mut h) = (0, 0);
            if self
                .engine
                .GetNativeVideoSize(Some(&mut w), Some(&mut h))
                .is_err()
                || w == 0
                || h == 0
            {
                return;
            }
            if self
                .texture
                .as_ref()
                .is_none_or(|(_, tw, th)| (*tw, *th) != (w, h))
            {
                self.bitmap = None;
                self.texture = None;
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: w,
                    Height: h,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                };
                let mut texture = None;
                if gpu
                    .d3d
                    .CreateTexture2D(&desc, None, Some(&mut texture))
                    .is_err()
                {
                    return;
                }
                let Some(texture) = texture else { return };
                let Ok(surface) = texture.cast::<IDXGISurface>() else {
                    return;
                };
                let props = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
                    colorContext: std::mem::ManuallyDrop::new(None),
                };
                self.bitmap = gpu
                    .dc
                    .CreateBitmapFromDxgiSurface(&surface, Some(&props))
                    .ok();
                self.texture = Some((texture, w, h));
            }
            if let Some((texture, w, h)) = &self.texture {
                let target = RECT {
                    left: 0,
                    top: 0,
                    right: *w as i32,
                    bottom: *h as i32,
                };
                if self
                    .engine
                    .TransferVideoFrame(texture, None, &target, None)
                    .is_ok()
                {
                    self.last = time;
                }
            }
        }
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        // SAFETY: Stops our own engine before it is released.
        unsafe {
            let _ = self.engine.Shutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_gifs_and_videos_play() {
        assert!(playable(r"C:\w\loop.GIF"));
        assert!(playable(r"C:\w\sea.mp4"));
        assert!(!playable(r"C:\w\still.png"));
        assert!(!playable("noext"));
    }

    #[test]
    fn frames_follow_their_delays() {
        let image = || IconImage {
            width: 1,
            height: 1,
            bgra: vec![0; 4],
        };
        let frames = vec![
            (image(), Duration::from_millis(100)),
            (image(), Duration::from_millis(300)),
        ];
        let at = |ms| frame_at(&frames, Duration::from_millis(ms)).map(|(n, _)| n);
        assert_eq!(at(0), Some(0));
        assert_eq!(at(150), Some(1));
        assert_eq!(at(420), Some(0));
        assert_eq!(gif_delay(0), Duration::from_millis(100));
        assert_eq!(gif_delay(4), Duration::from_millis(40));
    }
}

#[cfg(test)]
mod live_tests {
    use super::*;

    /// `NORBANNER_LIVE_GIF=<file.gif> cargo test -- --ignored gif_decodes`
    #[test]
    #[ignore = "needs a GIF file"]
    fn gif_decodes() {
        let Ok(path) = std::env::var("NORBANNER_LIVE_GIF") else {
            return;
        };
        // SAFETY: COM for this test thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let frames = gif_frames(Path::new(&path)).unwrap_or_default();
        println!("{} frames", frames.len());
        assert!(frames.len() > 1);
    }

    /// `NORBANNER_LIVE_VIDEO=<file.mp4> cargo test -- --ignored video_plays`
    #[test]
    #[ignore = "needs a video file and a GPU"]
    fn video_plays() {
        let Ok(path) = std::env::var("NORBANNER_LIVE_VIDEO") else {
            return;
        };
        // SAFETY: COM for this test thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let Ok(gpu) = Gpu::new() else {
            panic!("no GPU");
        };
        let mut video = match Video::open(Path::new(&path), &gpu) {
            Ok(video) => video,
            Err(error) => panic!("could not open the video: {error}"),
        };
        let start = Instant::now();
        let mut frames = 0;
        let mut last = -1;
        while start.elapsed() < Duration::from_secs(3) {
            video.advance(&gpu);
            if video.last != last && video.bitmap.is_some() {
                frames += 1;
                last = video.last;
            }
            thread::sleep(Duration::from_millis(16));
        }
        println!("{frames} frames in 3 s");
        assert!(frames > 10);
    }
}
