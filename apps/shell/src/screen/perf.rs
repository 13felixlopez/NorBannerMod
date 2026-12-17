//! What a frame costs, off the screen, with the user's own settings:
//! `cargo test --release -p norbanner frame_cost -- --ignored --nocapture`.

use std::{sync::Arc, time::Duration};

use anyhow::Context;
use norbanner_shell::wallpaper;
use norbanner_theme::{Theme, Variant};
use windows::Win32::{
    Foundation::FILETIME,
    System::Threading::{GetCurrentThread, GetThreadTimes},
};

use super::*;
use crate::{
    modules::widgets,
    state::{ActiveWindow, Clock, LyricsView},
};

/// Processor time this thread has used, in milliseconds.
fn thread_ms() -> f64 {
    let mut t = [FILETIME::default(); 4];
    let [a, b, kernel, user] = &mut t;
    // SAFETY: Out-pointers are valid locals.
    let _ = unsafe { GetThreadTimes(GetCurrentThread(), a, b, kernel, user) };
    [t[2], t[3]]
        .iter()
        .map(|t| ((u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)) as f64 / 1e4)
        .sum()
}

/// Draws `frame` many times: milliseconds of processor and of graphics
/// card for each.
fn cost(gpu: &Gpu, name: &str, mut frame: impl FnMut(u32)) {
    for i in 0..10 {
        frame(i);
    }
    const FRAMES: u32 = 150;
    let before = thread_ms();
    let card: f64 = (0..FRAMES).map(|i| gpu.timed(|| frame(i))).sum();
    let cpu = thread_ms() - before;
    println!(
        "{name:<28} cpu {:6.2} ms   gpu {:6.2} ms",
        cpu / f64::from(FRAMES),
        card / f64::from(FRAMES)
    );
}

#[test]
#[ignore = "measures; needs a GPU and the user's settings"]
fn frame_cost() -> Result<()> {
    // SAFETY: COM for this test thread.
    let _ = unsafe {
        windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        )
    };
    register_class()?;
    let gpu = Gpu::new()?;
    let (config, _) = norbanner_config::load_or_default(&norbanner_config::default_path());
    let (w, h) = (1366, 768);
    let wall = wallpaper::current()
        .and_then(|path| wallpaper::full(&path, w as u32))
        .context("no wallpaper")?;
    let source = norbanner_theme::source_from_pixels(&wallpaper::pixels_of(&wall)).unwrap_or(0);
    let mut palette = Theme::from_source(source, true, Variant::Fidelity).palette;
    if config.theme.liquid_glass {
        palette = palette.liquid(true);
    }
    let apps = norbanner_shell::apps::list();
    let mut launcher = LauncherState::default();
    launcher.refresh(&apps, &config);
    let mut song = crate::media::Track::default();
    song.title = "Rain Over Me".into();
    song.artist = "Pitbull".into();
    song.playing = true;
    song.timeline = crate::media::Timeline::starting(Duration::from_secs(60), 1.0);
    let lrc: String = (0..20)
        .map(|i| {
            format!(
                "[00:{:02}.00]Let it rain over me, let it rain tonight\n",
                i * 3
            )
        })
        .collect();
    let mut state = SystemState {
        clock: Clock::now(),
        apps: Arc::new(apps),
        wallpaper: Some((1, Arc::new(wall))),
        active: Some(ActiveWindow {
            hwnd: 0,
            title: "Explorador de archivos".into(),
            app_id: "Microsoft.Windows.Explorer".into(),
        }),
        media: Some(song),
        cover_color: Some(palette.primary),
        lyrics: Some(LyricsView {
            lines: Arc::new(norbanner_core::lyrics::parse(&lrc)),
            current: Some(0),
            previous: None,
            changed: Instant::now(),
            words: 0,
            previous_words: 0,
            word_changed: Instant::now(),
            offset_ms: 20_000,
            offset_changed: None,
        }),
        ..Default::default()
    };
    state.spectrum.level = 0.5;
    let rect = RECT {
        left: -20_000,
        top: 0,
        right: -20_000 + w,
        bottom: h,
    };
    let mut screen = Screen::new(&gpu, 1, rect, 1.0)?;
    let tokens = Tokens::for_scale(&config, 1.0);
    let session = SessionState::default();
    for (name, pane, neon) in [
        ("bar, panes + neon", "pane", true),
        ("bar, panes", "pane", false),
        ("bar, clear + neon", "clear", true),
    ] {
        let mut config = config.clone();
        config.theme.glass_frame = pane.into();
        config.appearance.neon_frame = neon;
        cost(&gpu, name, |_| {
            let _ = screen.draw(
                &gpu,
                &config,
                &tokens,
                &palette,
                &state,
                &launcher,
                &session,
                Instant::now(),
            );
        });
    }
    let all = config.desktop.widgets.clone();
    let mut sets = vec![("desktop, no widgets".to_string(), Vec::new())];
    sets.extend(
        all.iter()
            .map(|w| (format!("desktop, {} {}", w.kind, w.style), vec![w.clone()])),
    );
    sets.push(("desktop, all".into(), all.clone()));
    for (name, set) in sets {
        let bounds = Rect::new(0.0, 0.0, w as f32, h as f32);
        cost(&gpu, &name, |_| {
            let mut glass = crate::ui::glass(&config, &palette);
            if let Some((look, _)) = &mut glass {
                look.wallpaper = gpu.wallpaper_picture(&state.wallpaper, w as u32, h as u32);
            }
            let mut hits = Vec::new();
            let _ = gpu.frame_clear(&mut screen.surface, 96.0, |p| {
                p.glass = glass;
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
                widgets::draw(
                    &mut ui,
                    bounds,
                    &set,
                    widgets::DeskView::default(),
                    widgets::DeskExtras {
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
                    },
                );
            });
        });
    }
    // Only the widgets that move, as while a song plays.
    let bounds = Rect::new(0.0, 0.0, w as f32, h as f32);
    let safe = widgets::safe_area(&config, &tokens, bounds);
    let placed: Vec<(usize, Rect)> = all
        .iter()
        .enumerate()
        .map(|(i, w)| (i, widgets::rect_of(w, bounds, safe)))
        .collect();
    let moving = widgets::moving(&all, &placed, &[], bounds);
    println!("{} of {} widgets move", moving.len(), all.len());
    let parts: Vec<RECT> = moving
        .iter()
        .map(|(_, _, reach)| widgets::pixels(*reach, 1.0))
        .collect();
    if parts.is_empty() {
        return Ok(());
    }
    cost(&gpu, "desktop, what moves", |_| {
        let mut hits = Vec::new();
        let _ = gpu.frame_parts(&mut screen.surface, 96.0, &parts, |p| {
            p.glass = crate::ui::glass(&config, &palette);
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
            widgets::draw_moving(&mut ui, bounds, &all, &moving, (palette, palette, true));
        });
    });
    // Drawn in parts or whole, the picture is the same: a still moment of a
    // song, with the two buffers holding what each way left in them.
    if let Some(song) = &mut state.media {
        song.timeline = crate::media::Timeline::starting(Duration::from_secs(60), 0.0);
    }
    let still = Instant::now();
    for (pane, neon) in [("pane", true), ("soft", true), ("clear", false)] {
        let mut config = config.clone();
        config.theme.glass_frame = pane.into();
        config.appearance.neon_frame = neon;
        let mut pictures = Vec::new();
        for fresh in [true, false] {
            screen.dirty = true;
            for _ in 0..7 {
                screen.draw(
                    &gpu, &config, &tokens, &palette, &state, &launcher, &session, still,
                )?;
                screen.dirty = fresh;
            }
            pictures.push(screen.surface.pixels(&gpu)?);
        }
        println!("bar {pane}: differs by {:?}", apart(&pictures));
    }
    let mut pictures = Vec::new();
    for whole in [true, false] {
        for n in 0..6 {
            let mut hits = Vec::new();
            let draw = |p: &mut crate::render::Painter| {
                let mut ui = Ui {
                    p,
                    pal: &palette,
                    t: &tokens,
                    config: &config,
                    state: &state,
                    hits: &mut hits,
                    pointer: None,
                    pressed: false,
                    now: still,
                    layer: palette.surface_container,
                };
                let palettes = (palette, palette, true);
                if whole || n < 2 {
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
                        palettes,
                    };
                    widgets::draw(&mut ui, bounds, &all, widgets::DeskView::default(), extras);
                } else {
                    widgets::draw_moving(&mut ui, bounds, &all, &moving, palettes);
                }
            };
            if whole || n < 2 {
                gpu.frame_clear(&mut screen.surface, 96.0, draw)?;
            } else {
                gpu.frame_parts(&mut screen.surface, 96.0, &parts, draw)?;
            }
        }
        pictures.push(screen.surface.pixels(&gpu)?);
    }
    if let Some(folder) = std::env::var_os("NORBANNER_PREVIEW") {
        std::fs::write(
            std::path::Path::new(&folder).join("desk.bgra"),
            &pictures[1].bgra,
        )?;
    }
    println!("desktop: differs by {:?}", apart(&pictures));
    Ok(())
}

/// The largest difference between two pictures, and how many bytes differ
/// by more than 2.
fn apart(pictures: &[norbanner_shell::icons::IconImage]) -> (u8, usize) {
    let pairs = || pictures[0].bgra.iter().zip(&pictures[1].bgra);
    (
        pairs().map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0),
        pairs().filter(|(a, b)| a.abs_diff(**b) > 2).count(),
    )
}
