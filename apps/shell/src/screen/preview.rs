//! Draws the shell to pictures, off the screen, to look at a theme without
//! replacing the running shell:
//! `NORBANNER_PREVIEW=<folder> cargo test -p norbanner preview -- --ignored`.
//!
//! The folder holds `wall.png` (the wallpaper) and `back.png` (what would be
//! behind the panels), as large as the picture to draw; each result is
//! written there as raw premultiplied BGRA.

use std::{path::PathBuf, sync::Arc, time::Duration};

use norbanner_config::Mode;
use norbanner_shell::wallpaper;
use norbanner_theme::{Theme, Variant};

use super::*;
use crate::state::{ActiveWindow, Clock};

#[test]
#[ignore = "writes pictures of the shell; needs a GPU and NORBANNER_PREVIEW"]
fn preview() -> Result<()> {
    let Ok(folder) = std::env::var("NORBANNER_PREVIEW") else {
        return Ok(());
    };
    let folder = PathBuf::from(folder);
    // SAFETY: COM for this test thread.
    let _ = unsafe {
        windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        )
    };
    register_class()?;
    let gpu = Gpu::new()?;
    let (mut config, _) = norbanner_config::load_or_default(&norbanner_config::default_path());
    config.appearance.neon_frame = false;
    let saved = config.clone();
    let wall = wallpaper::full(&folder.join("wall.png"), 4096);
    let back = wallpaper::full(&folder.join("back.png"), 4096);
    let (Some(wall), Some(back)) = (wall, back) else {
        anyhow::bail!("wall.png and back.png are needed");
    };
    let (w, h) = (back.width as i32, back.height as i32);
    let source = norbanner_theme::source_from_pixels(&wallpaper::pixels_of(&wall)).unwrap_or(0);
    let apps = norbanner_shell::apps::list();
    let mut launcher = LauncherState::default();
    launcher.taskbar = config.bar.pins.clone().unwrap_or_default();
    launcher.refresh(&apps, &config);
    let mut state = SystemState {
        clock: Clock::now(),
        apps: Arc::new(apps),
        user_name: "Norbanner".into(),
        wallpaper: Some((1, Arc::new(wall))),
        active: Some(ActiveWindow {
            hwnd: 0,
            title: "Explorador de archivos".into(),
            app_id: "Microsoft.Windows.Explorer".into(),
        }),
        network: Some(norbanner_shell::status::network()),
        ..Default::default()
    };
    let mut song = crate::media::Track::default();
    song.title = "Rain Over Me".into();
    song.artist = "Pitbull".into();
    song.playing = true;
    state.media = Some(song);
    state.usage = norbanner_shell::sysinfo::Sampler::default().sample();
    state.icons.start(HWND::default());
    state.battery = Some(norbanner_shell::system::Battery {
        percent: 79,
        charging: true,
        saver: false,
    });
    for name in ["wall.png", "back.png"] {
        let path = folder.join(name);
        if let Some(image) = wallpaper::thumbnail(&path, 128) {
            state.shelf.thumbs.insert(path.clone(), Arc::new(image));
        }
        state.shelf.items.push(path);
    }
    state.shelf.items.push(r"C:\Windows\notepad.exe".into());
    for dark in [true, false] {
        config.theme.mode = if dark { Mode::Dark } else { Mode::Light };
        config.theme.liquid_glass = true;
        config.theme.glass_frame = "soft".into();
        let palette = Theme::from_source(source, dark, Variant::Fidelity)
            .palette
            .liquid(dark);
        for view in [
            "bar",
            "bar-side",
            "bar-clear",
            "bar-half",
            "bar-pane",
            "bar-pane-half",
            "bar-pane-solid",
            "bar-pane-side",
            "bar-whole",
            "dashboard",
            "launcher",
            "session",
            // As the settings have the frame and the bar.
            "own-bar",
            "own-dashboard",
            "own-launcher",
            "own-commands",
            "own-gallery",
            "own-beside",
        ] {
            // `NORBANNER_PREVIEW_ONLY=own` draws only some.
            if std::env::var("NORBANNER_PREVIEW_ONLY").is_ok_and(|only| !view.contains(&only)) {
                continue;
            }
            // Far from every monitor.
            let rect = RECT {
                left: -20_000,
                top: 0,
                right: -20_000 + w,
                bottom: h,
            };
            let mut screen = Screen::new(&gpu, 1, rect, 1.0)?;
            let own = view.strip_prefix("own-");
            let mut config = config.clone();
            if own.is_some() {
                config
                    .theme
                    .glass_frame
                    .clone_from(&saved.theme.glass_frame);
                config.theme.frame_transparency = saved.theme.frame_transparency;
                config.theme.liquid_glass = saved.theme.liquid_glass;
                // A drawer out of the bar itself.
                if view == "own-beside" {
                    config.launcher.side = config.bar.side;
                }
            }
            launcher.clear();
            launcher.query = match view {
                "own-commands" => ">".into(),
                "own-gallery" => ">wallpaper ".into(),
                _ => String::new(),
            };
            launcher.refresh(&state.apps, &config);
            if let Some(gallery) = &mut launcher.gallery {
                loop {
                    let wanted = gallery.wanted(&launcher.items, launcher.first);
                    if wanted.is_empty() {
                        break;
                    }
                    for path in wanted {
                        let image = wallpaper::preview(&path, 320);
                        gallery.arrived(&path, image);
                    }
                }
            }
            if own.is_none() {
                config.bar.centered = view != "bar-whole";
                config.theme.glass_frame = if view.starts_with("bar-pane") {
                    "pane"
                } else if matches!(view, "bar-clear" | "bar-half") {
                    "clear"
                } else {
                    "soft"
                }
                .into();
                config.theme.frame_transparency = match view {
                    "bar-half" => 0.4,
                    "bar-pane-half" => 0.5,
                    "bar-pane-solid" => 0.0,
                    _ => 1.0,
                };
                config.bar.side = if matches!(view, "bar-side" | "bar-pane-side") {
                    norbanner_config::Side::Left
                } else {
                    norbanner_config::Side::Bottom
                };
            }
            let now = Instant::now();
            match own.unwrap_or(view) {
                "dashboard" => screen.dashboard.set(true, 0.0, now),
                "launcher" | "commands" | "gallery" | "beside" => {
                    screen.launcher.set(true, 0.0, now)
                }
                "session" => screen.session.set(true, 0.0, now),
                _ => {}
            }
            let tokens = Tokens::for_scale(&config, 1.0);
            let session = SessionState::default();
            // Both buffers, and time for the icons to arrive.
            for _ in 0..if dark && view != "session" { 25 } else { 6 } {
                screen.behind = gpu.picture(&back, back.width, back.height);
                state.icons.receive();
                screen.draw(
                    &gpu,
                    &config,
                    &tokens,
                    &palette,
                    &state,
                    &launcher,
                    &session,
                    Instant::now() + Duration::from_secs(5),
                )?;
                std::thread::sleep(Duration::from_millis(60));
            }
            let image = screen.surface.pixels(&gpu)?;
            let name = format!("{view}-{}.bgra", if dark { "dark" } else { "light" });
            std::fs::write(folder.join(name), &image.bgra)?;
        }
    }
    Ok(())
}

/// The depth clock over `wall.png`, written as `depth.bgra`.
#[test]
#[ignore = "writes a picture; needs a GPU and NORBANNER_PREVIEW"]
fn depth_clock() -> Result<()> {
    use crate::modules::widgets;
    let Ok(folder) = std::env::var("NORBANNER_PREVIEW") else {
        return Ok(());
    };
    let folder = PathBuf::from(folder);
    // SAFETY: COM for this test thread.
    let _ = unsafe {
        windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        )
    };
    register_class()?;
    let gpu = Gpu::new()?;
    let (config, _) = norbanner_config::load_or_default(&norbanner_config::default_path());
    let Some(wall) = wallpaper::full(&folder.join("wall.png"), 4096) else {
        anyhow::bail!("wall.png is needed");
    };
    let (w, h) = (wall.width as i32, wall.height as i32);
    let began = Instant::now();
    let subject = norbanner_shell::subject::cut_out(&wall);
    println!("subject: {} in {:?}", subject.is_some(), began.elapsed());
    let state = SystemState {
        clock: Clock::now(),
        wallpaper: Some((1, Arc::new(wall))),
        subject: Some((1, subject.map(Arc::new))),
        ..Default::default()
    };
    let mut config = config;
    config.desktop.wallpaper = true;
    let clock = norbanner_config::Widget {
        kind: "clock".into(),
        style: "depth".into(),
        x: 0.25,
        y: 0.08,
        width: 680.0,
        height: 300.0,
        ..Default::default()
    };
    let palette = Theme::from_source(0x00e0_4060, true, Variant::Fidelity).palette;
    let rect = RECT {
        left: -20_000,
        top: 0,
        right: -20_000 + w,
        bottom: h,
    };
    let mut screen = Screen::new(&gpu, 1, rect, 1.0)?;
    let tokens = Tokens::for_scale(&config, 1.0);
    let mut hits = Vec::new();
    gpu.frame_clear(&mut screen.surface, 96.0, |p| {
        let mut ui = Ui {
            p,
            pal: &palette,
            t: &tokens,
            config: &config,
            state: &state,
            hits: &mut hits,
            pointer: None,
            pressed: false,
            now: Instant::now(),
            layer: palette.surface_container,
        };
        let extras = widgets::DeskExtras {
            icons: &[],
            fences: &[],
            band: None,
            dragged: None,
            hover: None,
            hover_left: None,
            slots: &[],
            targets: &[],
            drop_fence: None,
            drop_fade: 0.0,
            palettes: (palette, palette, true),
        };
        let bounds = Rect::new(0.0, 0.0, w as f32, h as f32);
        widgets::draw(
            &mut ui,
            bounds,
            &[clock],
            widgets::DeskView::default(),
            extras,
        );
    })?;
    // The frame drawn is the other buffer now.
    gpu.frame_parts(&mut screen.surface, 96.0, &[], |_| {})?;
    std::fs::write(
        folder.join("depth.bgra"),
        &screen.surface.pixels(&gpu)?.bgra,
    )?;
    Ok(())
}

/// The desktop as its layer draws it, with folders and, when `NORBANNER_LIVE`
/// names a GIF or a video, that playing behind everything: written as
/// `desktop.bgra`.
#[test]
#[ignore = "writes a picture; needs a GPU and NORBANNER_PREVIEW"]
fn desktop() -> Result<()> {
    use crate::modules::widgets::{self, DeskIcon};
    let Ok(folder) = std::env::var("NORBANNER_PREVIEW") else {
        return Ok(());
    };
    let folder = PathBuf::from(folder);
    // SAFETY: COM for this test thread.
    let _ = unsafe {
        windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        )
    };
    register_class()?;
    let gpu = Gpu::new()?;
    let (mut config, _) = norbanner_config::load_or_default(&norbanner_config::default_path());
    config.desktop.wallpaper = true;
    config.desktop.icon_size = "large".into();
    let Some(wall) = wallpaper::full(&folder.join("wall.png"), 4096) else {
        anyhow::bail!("wall.png is needed");
    };
    let (w, h) = (wall.width as i32, wall.height as i32);
    let mut live = std::env::var("NORBANNER_LIVE")
        .ok()
        .and_then(|path| crate::live_wallpaper::Live::open(&path, w as u32, &gpu));
    if let Some(live) = &mut live {
        let began = Instant::now();
        while !live.shown() && began.elapsed() < Duration::from_secs(5) {
            live.advance(&gpu, Instant::now());
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    let mut blurred = crate::backdrop::shrink(&wall, 360);
    crate::backdrop::blur(&mut blurred, 12);
    let source = norbanner_theme::source_from_pixels(&wallpaper::pixels_of(&wall)).unwrap_or(0);
    let state = SystemState {
        clock: Clock::now(),
        wallpaper: Some((1, Arc::new(wall))),
        backdrop: Some((1, Arc::new(blurred))),
        live: live
            .as_ref()
            .is_some_and(crate::live_wallpaper::Live::shown),
        notice: Some(crate::modules::notice::Notice {
            kind: crate::modules::notice::Kind::Failed,
            title: crate::strings::word("wall_live_failed").into(),
            body: crate::strings::word("wall_live_failed_body").into(),
            at: Instant::now(),
        }),
        ..Default::default()
    };
    let palette = Theme::from_source(source, true, Variant::Fidelity).palette;
    let rect = RECT {
        left: -20_000,
        top: 0,
        right: -20_000 + w,
        bottom: h,
    };
    let mut screen = Screen::new(&gpu, 1, rect, 1.0)?;
    let tokens = Tokens::for_scale(&config, 1.0);
    let icons: Vec<DeskIcon> = (0..6)
        .map(|n| DeskIcon {
            id: format!("c:\\folder-{n}"),
            name: format!("Carpeta {n}"),
            rect: Rect::new(
                900.0 + n as f32 * 120.0,
                120.0 + n as f32 * 90.0,
                110.0,
                120.0,
            ),
            folder: true,
            selected: false,
        })
        .collect();
    let mut hits = Vec::new();
    let bounds = Rect::new(0.0, 0.0, w as f32, h as f32);
    gpu.frame_clear(&mut screen.surface, 96.0, |p| {
        if let Some(live) = &live {
            live.paint(p, bounds);
        }
        let mut ui = Ui {
            p,
            pal: &palette,
            t: &tokens,
            config: &config,
            state: &state,
            hits: &mut hits,
            pointer: None,
            pressed: false,
            now: Instant::now(),
            layer: palette.surface_container,
        };
        let extras = widgets::DeskExtras {
            icons: &icons,
            fences: &[],
            band: None,
            dragged: None,
            hover: None,
            hover_left: None,
            slots: &[],
            targets: &[],
            drop_fence: None,
            drop_fade: 0.0,
            palettes: (palette, palette, true),
        };
        widgets::draw(
            &mut ui,
            bounds,
            &config.desktop.widgets,
            widgets::DeskView::default(),
            extras,
        );
        let soon = Instant::now() + Duration::from_secs(1);
        crate::modules::notice::draw(&mut ui, bounds, 0.0, soon);
    })?;
    gpu.frame_parts(&mut screen.surface, 96.0, &[], |_| {})?;
    std::fs::write(
        folder.join("desktop.bgra"),
        &screen.surface.pixels(&gpu)?.bgra,
    )?;
    Ok(())
}
