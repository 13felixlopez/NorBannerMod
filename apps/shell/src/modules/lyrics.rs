//! A small island at the top that shows the line of the song being sung.
//! It hangs from the frame like the dashboard and gives way to it when the
//! pointer comes near the top edge.
//!
//! The line is drawn dim and a sweep of the accent colour fills it word by
//! word as it is sung. Between changes nothing is drawn: a timer wakes the
//! shell when the next word or line starts, and each change is a short
//! animation (the sweep reaching the new word, or the old line rising while
//! the new one comes up from below). Scrolling over the island moves the
//! timing a quarter second at a time, for versions that are slightly off.

use std::time::{Duration, Instant};

use norbanner_core::{anim::Curve, geom::Rect};

use crate::{
    actions::Action,
    icons,
    media::Control,
    render::paint::TextStyle,
    state::LyricsView,
    ui::{Ctx, Ui},
};

/// How long a line change takes at the normal animation speed.
const LINE: Duration = Duration::from_millis(420);
/// How long the sweep takes to reach a new word.
const WORD: Duration = Duration::from_millis(180);
/// How long a timing correction stays on the island after a scroll.
const OFFSET_SHOWN: Duration = Duration::from_millis(1600);

/// How the lyrics move (Settings → Panels).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The accent colour fills the line word by word.
    Sweep,
    /// The word being sung lights up.
    Word,
    /// Whole lines, sliding up.
    Line,
    /// Whole lines, fading into each other.
    Fade,
    /// Each word swept by a soft light, lifting and glowing as it is sung
    /// (see `lyric_fx`).
    Beautiful,
}

impl Mode {
    pub fn from(name: &str) -> Self {
        match name {
            "word" => Self::Word,
            "line" => Self::Line,
            "fade" => Self::Fade,
            "beautiful" => Self::Beautiful,
            _ => Self::Sweep,
        }
    }

    /// Whether words are followed (the shell then wakes for each word, not
    /// only for each line).
    pub fn by_word(self) -> bool {
        matches!(self, Self::Sweep | Self::Word)
    }
}

/// The song's title, artist and controls row, above the line.
fn header_height(t: &crate::tokens::Tokens) -> f32 {
    (t.font.small * 1.5).max(26.0)
}

fn button_size(t: &crate::tokens::Tokens) -> f32 {
    header_height(t).clamp(24.0, 30.0)
}

pub fn size(ctx: &Ctx) -> (f32, f32) {
    let t = ctx.t;
    if ctx.config.dashboard.lyrics_collapsed {
        return collapsed_size(ctx);
    }
    let h = t.padding.medium * 2.0
        + header_height(t)
        + t.spacing.small * 0.5
        + t.font.normal * 1.6;
    ((t.dash_media_width * 2.6).max(380.0), h)
}

pub fn collapsed_size(ctx: &Ctx) -> (f32, f32) {
    let t = ctx.t;
    let btn = button_size(t);
    let gap = t.spacing.small * 0.75;
    let wave_w = (btn * 0.55 * 0.16).max(2.0) * 8.2;
    let grip_w = 10.0;
    let w = t.padding.medium * 2.0 + grip_w + wave_w + btn * 4.0 + gap * 6.0 + 6.0;
    let h = t.padding.small * 2.0 + btn + 4.0;
    (w.max(190.0), h.max(38.0))
}

/// Subtle six-dot grip signalling that the island can be dragged anywhere.
fn grip(ui: &mut Ui, x: f32, cy: f32) -> f32 {
    let color = ui.pal.on_surface_variant.with_alpha(0.65);
    let dot = 2.4;
    let step = 4.5;
    for col in 0..2 {
        for row in -1..=1 {
            let dx = x + col as f32 * step;
            let dy = cy + row as f32 * step - dot / 2.0;
            ui.p.rect(Rect::new(dx, dy, dot, dot), dot / 2.0, color);
        }
    }
    step + dot
}

/// Player controls (previous, play/pause, next) plus the hide/show toggle,
/// styled with clear fills so they stay noticeable over any background.
fn controls_row(ui: &mut Ui, right_x: f32, cy: f32, collapsed: bool) -> f32 {
    let t = *ui.t;
    let pal = *ui.pal;
    let btn = button_size(&t);
    let gap = t.spacing.small * 0.7;
    let sep_gap = gap + 4.0;
    let total_w = btn * 4.0 + gap * 2.0 + sep_gap;
    let mut bx = right_x - total_w;
    let y = cy - btn / 2.0;
    let icon_sz = (btn * 0.66).max(16.0);
    let track = ui.state.media.as_ref();
    let playing = track.is_some_and(|m| m.playing);

    let secondary_bg = pal.surface_container_highest.with_alpha(0.92);
    let disabled_bg = pal.surface_container_high.with_alpha(0.5);
    let controls = [
        (
            icons::SKIP_PREVIOUS,
            Control::Previous,
            track.is_some_and(|m| m.previous),
        ),
        (
            if playing {
                icons::PAUSE
            } else {
                icons::PLAY_ARROW
            },
            Control::PlayPause,
            track.is_some_and(|m| m.toggle),
        ),
        (
            icons::SKIP_NEXT,
            Control::Next,
            track.is_some_and(|m| m.next),
        ),
    ];

    for (glyph, control, enabled) in controls {
        let b = Rect::new(bx, y, btn, btn);
        let is_play = control == Control::PlayPause;
        if enabled {
            let (bg, fg) = if is_play {
                (Some(pal.primary), pal.on_primary)
            } else {
                (Some(secondary_bg), pal.on_surface)
            };
            ui.icon_button(b, glyph, icon_sz, 1.0, bg, fg, Action::Media(control));
        } else {
            let radius = btn / 2.0;
            ui.p.rect(b, radius, disabled_bg);
            let (bcx, bcy) = b.center();
            ui.p.icon(glyph, bcx, bcy, icon_sz, 1.0, pal.outline);
        }
        bx += btn + gap;
    }

    // Visual divider between playback controls and the hide/show toggle.
    let sep_x = bx - gap / 2.0 + 1.0;
    let sep_h = btn * 0.58;
    ui.p.rect(
        Rect::new(sep_x, cy - sep_h / 2.0, 1.5, sep_h),
        0.75,
        pal.outline.with_alpha(0.5),
    );
    bx += sep_gap - gap;

    let toggle_rect = Rect::new(bx, y, btn, btn);
    let (toggle_glyph, toggle_bg, toggle_fg) = if collapsed {
        (
            icons::MUSIC_NOTE,
            Some(pal.primary_container),
            pal.on_primary_container,
        )
    } else {
        (
            icons::EXPAND_LESS,
            Some(pal.secondary_container),
            pal.on_secondary_container,
        )
    };
    ui.icon_button(
        toggle_rect,
        toggle_glyph,
        icon_sz,
        1.0,
        toggle_bg,
        toggle_fg,
        Action::ToggleLyricsCollapsed,
    );

    total_w
}

/// The little wave beside the title: bars that rise and fall while the
/// song plays and rest low while it is paused. `time` is in seconds.
fn wave(ui: &mut Ui, x: f32, cy: f32, height: f32, playing: bool, time: f32) -> f32 {
    const BARS: [(f32, f32); 5] = [(7.1, 0.0), (9.3, 1.3), (6.2, 2.1), (8.4, 0.7), (7.7, 2.8)];
    let pal = *ui.pal;
    let bar = (height * 0.16).max(2.0);
    let gap = bar * 0.8;
    for (i, (speed, phase)) in BARS.iter().enumerate() {
        let level = if playing {
            0.3 + 0.7 * (time * speed + phase).sin().abs()
        } else {
            0.25
        };
        let h = height * level;
        let bx = x + i as f32 * (bar + gap);
        ui.p.rect(Rect::new(bx, cy - h / 2.0, bar, h), bar / 2.0, pal.primary);
    }
    BARS.len() as f32 * (bar + gap) - gap
}

/// The title row: drag grip, wave + "title · artist", and playback + hide controls.
fn header(ui: &mut Ui, row: Rect) {
    let t = *ui.t;
    let pal = *ui.pal;
    let (_, cy) = row.center();
    let controls_w = controls_row(ui, row.right(), cy, false);
    let grip_w = grip(ui, row.x, cy);
    let gap = t.spacing.small;
    let left_start = row.x + grip_w + gap;
    let avail = (row.w - grip_w - controls_w - gap * 2.5).max(0.0);

    let Some(track) = ui.state.media.clone() else {
        return;
    };
    let label = if track.artist.is_empty() {
        track.title.clone()
    } else {
        format!("{} · {}", track.title, track.artist)
    };
    let style = TextStyle::new(t.font.small).weight(500.0);
    let wave_h = (row.h * 0.56).min(16.0);
    let started = ui.state.started.unwrap_or(ui.now);
    let time = ui.now.saturating_duration_since(started).as_secs_f32();
    let drawn = wave(ui, left_start, cy, wave_h, track.playing, time);
    let text_w = (avail - drawn - gap).max(0.0);
    if text_w > 8.0 {
        ui.p.text(
            &label,
            Rect::new(left_start + drawn + gap, row.y, text_w, row.h),
            style,
            pal.on_surface,
        );
    }
}

fn draw_collapsed(ui: &mut Ui, rect: Rect) {
    let t = *ui.t;
    let (_, cy) = rect.center();
    let pad = t.padding.medium;
    let x = rect.x + pad;
    let grip_w = grip(ui, x, cy);
    let gap = t.spacing.small * 0.75;
    let wave_h = (button_size(&t) * 0.55).min(16.0);
    let playing = ui.state.media.as_ref().is_some_and(|m| m.playing);
    let started = ui.state.started.unwrap_or(ui.now);
    let time = ui.now.saturating_duration_since(started).as_secs_f32();
    let _ = wave(ui, x + grip_w + gap, cy, wave_h, playing, time);
    let _ = controls_row(ui, rect.right() - pad, cy, true);
}

fn progress(since: Instant, length: Duration, anim_scale: f32, now: Instant) -> f32 {
    let length = length.as_secs_f32() * anim_scale.max(0.0);
    if length <= 0.0 {
        return 1.0;
    }
    (now.saturating_duration_since(since).as_secs_f32() / length).clamp(0.0, 1.0)
}

/// How often the wave moves while a song plays: smooth enough to read as
/// motion, far below the screen's rate (the island is all that changes).
pub const WAVE_FRAME: Duration = Duration::from_millis(66);

/// How often the island redraws while a song plays: smoother for the
/// Beautiful lyrics, which move every frame.
pub fn frame(animation: &str) -> Duration {
    if Mode::from(animation) == Mode::Beautiful {
        Duration::from_millis(16)
    } else {
        WAVE_FRAME
    }
}

/// Whether anything on the island is still moving (frames are needed).
pub fn moving(view: &LyricsView, anim_scale: f32, now: Instant) -> bool {
    progress(view.changed, LINE, anim_scale, now) < 1.0
        || progress(view.word_changed, WORD, anim_scale, now) < 1.0
        || view
            .offset_changed
            .is_some_and(|at| now.saturating_duration_since(at) < OFFSET_SHOWN)
}

pub fn draw(ui: &mut Ui, rect: Rect) {
    if ui.config.dashboard.lyrics_collapsed {
        draw_collapsed(ui, rect);
        return;
    }
    let t = *ui.t;
    let pal = *ui.pal;
    let content = Rect::new(
        rect.x + t.padding.large,
        rect.y + t.padding.medium,
        rect.w - t.padding.large * 2.0,
        rect.h - t.padding.medium * 2.0,
    );
    let header_h = header_height(&t);
    header(ui, Rect::new(content.x, content.y, content.w, header_h));
    let gap = t.spacing.small * 0.5;
    let inner = Rect::new(
        content.x,
        content.y + header_h + gap,
        content.w,
        (content.h - header_h - gap).max(1.0),
    );
    let Some(view) = ui.state.lyrics.clone() else {
        // No synced lyrics for this song (or still looking): a note.
        let (cx, cy) = inner.center();
        ui.p.icon(icons::MUSIC_NOTE, cx, cy, t.icon.medium, 1.0, pal.primary);
        return;
    };
    ui.scroll(rect, Action::LyricsOffset(0));
    let scale = ui.config.appearance.anim();
    let now = ui.now;
    let line_p = Curve::EmphasizedDecel.ease(progress(view.changed, LINE, scale, now));
    let word_p = Curve::StandardDecel.ease(progress(view.word_changed, WORD, scale, now));
    let mode = Mode::from(ui.config.dashboard.lyrics_animation.as_str());
    if mode == Mode::Beautiful && super::lyric_fx::island(ui, inner) {
        return;
    }
    // Fade swaps lines in place; the others slide them up.
    let rise = if mode == Mode::Fade {
        0.0
    } else {
        inner.h * 0.8
    };
    let before = ui.p.opacity;
    // `sung` is how many words are filled, and how many were before the
    // sweep started (it moves from one to the other).
    // Where the song is, with the user's correction: the sweep follows it.
    let position = ui
        .state
        .media
        .as_ref()
        .and_then(|track| track.timeline)
        .map(|timeline| {
            let at = timeline.position_at(now);
            let offset = Duration::from_millis(view.offset_ms.unsigned_abs().into());
            if view.offset_ms >= 0 {
                at + offset
            } else {
                at.saturating_sub(offset)
            }
        });
    let line = |ui: &mut Ui,
                index: Option<usize>,
                offset: f32,
                alpha: f32,
                sung: (usize, usize),
                at: Option<Duration>| {
        if alpha <= 0.01 {
            return;
        }
        ui.p.opacity = before * alpha;
        let Some(line) = index
            .and_then(|i| view.lines.get(i))
            .filter(|l| !l.text.is_empty())
        else {
            // Before the first line, and instrumental gaps.
            let (cx, cy) = Rect::new(inner.x, inner.y + offset, inner.w, inner.h).center();
            ui.p.icon(icons::MUSIC_NOTE, cx, cy, t.icon.medium, 1.0, pal.primary);
            return;
        };
        let mut style = TextStyle::new(t.font.normal).weight(500.0);
        let (full, _) = ui.p.measure(&line.text, style);
        if full > inner.w {
            style.size *= (inner.w / full).max(0.72);
        }
        let (width, _) = ui.p.measure(&line.text, style);
        let (cx, _) = inner.center();
        let r = Rect::new(cx - width / 2.0, inner.y + offset, width + 4.0, inner.h);
        if !mode.by_word() {
            ui.p.text(&line.text, r, style, pal.primary);
            return;
        }
        ui.p.text(
            &line.text,
            r,
            style,
            pal.on_surface_variant.with_alpha(0.55),
        );
        let reach = |ui: &mut Ui, words: usize| -> f32 {
            match words.checked_sub(1).and_then(|i| line.words.get(i)) {
                Some(word) => ui.p.measure(&line.text[..word.end], style).0,
                None => 0.0,
            }
        };
        let (to, from) = sung;
        if mode == Mode::Word {
            // Words already sung settle to the text colour; the one
            // being sung lights up in the accent.
            let done = reach(ui, to.saturating_sub(1));
            let end = reach(ui, to);
            if done > 0.5 {
                ui.p.clip(Rect::new(r.x - 2.0, r.y, done + 2.0, r.h));
                ui.p.text(&line.text, r, style, pal.on_surface);
                ui.p.unclip();
            }
            if end > done {
                let lit = if to == from { 1.0 } else { word_p };
                let saved = ui.p.opacity;
                ui.p.opacity = saved * lit;
                ui.p.clip(Rect::new(r.x + done, r.y, end - done + 2.0, r.h));
                ui.p.text(&line.text, r, style, pal.primary);
                ui.p.unclip();
                ui.p.opacity = saved;
            }
            return;
        }
        // The sweep follows the voice: through each word from when it
        // starts until the next one does, at the song's own position.
        // (The island already redraws for its wave while a song plays.)
        let fill = match (at, index) {
            (Some(at), Some(i)) => {
                let started = norbanner_core::lyrics::words_at(line, at);
                match started.checked_sub(1).map(|w| &line.words[w]) {
                    Some(word) => {
                        let next_line = view.lines.get(i + 1).map(|l| l.at);
                        let end = line
                            .words
                            .get(started)
                            .map(|w| w.at)
                            .or(next_line)
                            .unwrap_or(word.at + Duration::from_millis(800))
                            .min(word.at + Duration::from_millis(1500));
                        let span = end.saturating_sub(word.at).as_secs_f32().max(0.05);
                        let through =
                            (at.saturating_sub(word.at).as_secs_f32() / span).clamp(0.0, 1.0);
                        let start = reach(ui, started - 1);
                        start + (reach(ui, started) - start) * through
                    }
                    None => 0.0,
                }
            }
            // The line leaving, or no position: as far as the words sung.
            _ if to == from => reach(ui, to),
            _ => {
                let start = reach(ui, from);
                start + (reach(ui, to) - start) * word_p
            }
        };
        if fill > 0.5 {
            ui.p.clip(Rect::new(r.x - 2.0, r.y, fill + 2.0, r.h));
            ui.p.text(&line.text, r, style, pal.primary);
            ui.p.unclip();
        }
    };
    if line_p < 1.0 {
        // The line that just ended leaves fully sung.
        let all = view
            .previous
            .and_then(|i| view.lines.get(i))
            .map_or(0, |l| l.words.len());
        line(
            ui,
            view.previous,
            -rise * line_p,
            1.0 - line_p,
            (all, all),
            None,
        );
    }
    line(
        ui,
        view.current,
        rise * (1.0 - line_p),
        line_p,
        (view.words, view.previous_words),
        position,
    );
    ui.p.opacity = before;

    // The timing correction, for a moment after a scroll.
    if let Some(at) = view.offset_changed {
        let shown = now.saturating_duration_since(at);
        if shown < OFFSET_SHOWN {
            let fade = ((OFFSET_SHOWN - shown).as_secs_f32() / 0.4).clamp(0.0, 1.0);
            let label = format!("{:+.2} s", view.offset_ms as f32 / 1000.0);
            let style = TextStyle::new(t.font.small).weight(500.0);
            let (w, _) = ui.p.measure(&label, style);
            ui.p.opacity = before * fade;
            ui.p.text(
                &label,
                Rect::new(
                    rect.right() - w - t.padding.medium,
                    inner.y,
                    w + 4.0,
                    inner.h,
                ),
                style,
                pal.on_surface_variant,
            );
            ui.p.opacity = before;
        }
    }
}
