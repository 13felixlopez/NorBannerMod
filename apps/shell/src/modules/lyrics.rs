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
use norbanner_shell::privacy::PrivacyState;
use norbanner_theme::Color;

use crate::{
    actions::Action,
    icons,
    media::Control,
    render::paint::TextStyle,
    state::{Countdown, LyricsView, SystemState},
    strings::word,
    ui::{Ctx, Ui},
};

/// How long a line change takes at the normal animation speed.
const LINE: Duration = Duration::from_millis(420);
/// How long the sweep takes to reach a new word.
const WORD: Duration = Duration::from_millis(180);
/// How long a timing correction stays on the island after a scroll.
const OFFSET_SHOWN: Duration = Duration::from_millis(1600);
/// Pulsing red indicator for active camera usage.
const CAMERA_DOT: Color = Color::rgba(0.937, 0.267, 0.267, 1.0);
/// Pulsing amber indicator for active microphone usage.
const MIC_DOT: Color = Color::rgba(0.961, 0.620, 0.043, 1.0);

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

/// Whether the floating island has live status (active camera/microphone or a
/// running timer) to display as a Dynamic Island capsule or corner badge.
#[must_use]
pub fn has_live_status(state: &SystemState, now: Instant) -> bool {
    state.privacy.any_active() || state.timer.is_some_and(|timer| timer.ends > now)
}

/// Whether the island should render its lyrics layout (full or collapsed)
/// rather than the compact live-status Dynamic Island capsule.
#[must_use]
pub fn showing_lyrics(config: &norbanner_config::Config, state: &SystemState) -> bool {
    config.dashboard.lyrics
        && state.media.is_some()
        && (state.active.is_none() || config.dashboard.lyrics_pinned)
}

/// Compact label describing active camera/microphone usage (e.g. `"Cam · obs64"`
/// or `"Mic · Discord"`).
#[must_use]
pub fn privacy_label(privacy: &PrivacyState) -> Option<String> {
    let has_cam = !privacy.camera_apps.is_empty();
    let has_mic = !privacy.mic_apps.is_empty();
    if !has_cam && !has_mic {
        return None;
    }
    let kind = match (has_cam, has_mic) {
        (true, true) => format!("{} + {}", word("privacy_cam"), word("privacy_mic")),
        (true, false) => word("privacy_cam").to_owned(),
        (false, true) => word("privacy_mic").to_owned(),
        (false, false) => unreachable!(),
    };
    let app = privacy
        .camera_apps
        .first()
        .or_else(|| privacy.mic_apps.first())
        .map(String::as_str)
        .unwrap_or_default();
    if app.is_empty() {
        Some(kind)
    } else {
        Some(format!("{kind} · {app}"))
    }
}

/// Compact remaining countdown label (`MM:SS`, or `H:MM:SS` over an hour) for
/// an active timer.
#[must_use]
pub fn timer_label(timer: Option<Countdown>, now: Instant) -> Option<String> {
    let timer = timer?;
    if timer.ends <= now {
        return None;
    }
    let left = timer.ends.saturating_duration_since(now);
    let total = left.as_secs() + u64::from(left.subsec_millis() > 0);
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let seconds = total % 60;
    if hours > 0 {
        Some(format!("{hours}:{minutes:02}:{seconds:02}"))
    } else {
        Some(format!("{minutes:02}:{seconds:02}"))
    }
}

/// Smooth breathing opacity in `[0.55, 1.0]` for live privacy indicators.
fn pulse_alpha(started: Option<Instant>, now: Instant) -> f32 {
    let time = started
        .map(|s| now.saturating_duration_since(s).as_secs_f32())
        .unwrap_or(0.0);
    0.55 + 0.45 * (time * 3.8).sin().abs()
}

/// Accent colour and icon for the highest-priority active privacy sensor.
fn privacy_indicator(privacy: &PrivacyState) -> Option<(Color, char)> {
    if !privacy.camera_apps.is_empty() {
        Some((CAMERA_DOT, icons::MOVIE))
    } else if !privacy.mic_apps.is_empty() {
        Some((MIC_DOT, icons::MIC))
    } else {
        None
    }
}

pub fn size(ctx: &Ctx, now: Instant) -> (f32, f32) {
    if !showing_lyrics(ctx.config, ctx.state) {
        return live_capsule_size(ctx, now);
    }
    let t = ctx.t;
    if ctx.config.dashboard.lyrics_collapsed {
        return collapsed_size(ctx);
    }
    let h = t.padding.medium * 2.0 + header_height(t) + t.spacing.small * 0.5 + t.font.normal * 1.6;
    ((t.dash_media_width * 2.6).max(380.0), h)
}

pub fn live_capsule_size(ctx: &Ctx, now: Instant) -> (f32, f32) {
    let t = ctx.t;
    let btn = button_size(t);
    let gap = t.spacing.small * 0.75;
    let grip_w = 10.0;
    let mut w = t.padding.medium * 2.0 + grip_w + gap;

    let privacy = privacy_label(&ctx.state.privacy);
    let timer = timer_label(ctx.state.timer, now);

    if let Some(label) = &privacy {
        let dot_and_icon = 8.0 + gap * 0.6 + 16.0 + gap * 0.6;
        let text_w = (label.chars().count() as f32 * t.font.small * 0.62).clamp(64.0, 170.0);
        w += dot_and_icon + text_w;
    }
    if privacy.is_some() && timer.is_some() {
        w += gap * 2.0 + 2.0;
    }
    if let Some(countdown) = &timer {
        let text_w = (countdown.chars().count() as f32 * t.font.small * 0.65).max(40.0);
        w += 16.0 + gap * 0.6 + text_w + 18.0;
    }

    let h = (t.padding.small * 2.0 + btn + 4.0).max(38.0);
    (w.clamp(132.0, 380.0), h)
}

fn controls_width(t: &crate::tokens::Tokens) -> f32 {
    let btn = button_size(t);
    let side_btn = (btn * 0.86).round();
    let inner_gap = 2.0;
    let cap_pad_x = 4.0;
    let cap_w = cap_pad_x * 2.0 + side_btn * 2.0 + btn + inner_gap * 2.0;
    let toggle_gap = (t.spacing.small * 0.75).max(6.0);
    cap_w + toggle_gap + side_btn
}

pub fn collapsed_size(ctx: &Ctx) -> (f32, f32) {
    let t = ctx.t;
    let btn = button_size(t);
    let gap = t.spacing.small * 0.75;
    let wave_w = (btn * 0.55 * 0.16).max(2.0) * 8.2;
    let grip_w = 10.0;
    let w = t.padding.medium * 2.0 + grip_w + gap + wave_w + gap * 1.5 + controls_width(t);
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

/// Player controls (previous, play/pause, next) inside a subtle rounded
/// transport capsule, plus a clean collapse/expand toggle beside it.
fn controls_row(ui: &mut Ui, right_x: f32, cy: f32, collapsed: bool) -> f32 {
    let t = *ui.t;
    let pal = *ui.pal;
    let btn = button_size(&t);
    let side_btn = (btn * 0.86).round();
    let inner_gap = 2.0;
    let cap_pad_x = 4.0;
    let cap_w = cap_pad_x * 2.0 + side_btn * 2.0 + btn + inner_gap * 2.0;
    let cap_h = btn + 2.0;
    let toggle_gap = (t.spacing.small * 0.75).max(6.0);
    let total_w = controls_width(&t);

    let capsule = Rect::new(right_x - total_w, cy - cap_h / 2.0, cap_w, cap_h);
    let cap_r = cap_h / 2.0;
    ui.p.rect(capsule, cap_r, pal.surface_container_high.with_alpha(0.55));
    ui.p.outline(capsule, cap_r, 1.0, pal.outline_variant.with_alpha(0.28));

    let track = ui.state.media.as_ref();
    let playing = track.is_some_and(|m| m.playing);
    let can_prev = track.is_some_and(|m| m.previous);
    let can_toggle = track.is_some_and(|m| m.toggle);
    let can_next = track.is_some_and(|m| m.next);

    let side_icon = (btn * 0.54).max(14.0);
    let play_icon = (btn * 0.62).max(16.0);
    let muted_fg = pal.outline.with_alpha(0.55);

    // Previous (frameless ghost icon button).
    let prev_rect = Rect::new(
        capsule.x + cap_pad_x,
        cy - side_btn / 2.0,
        side_btn,
        side_btn,
    );
    if can_prev {
        ui.icon_button(
            prev_rect,
            icons::SKIP_PREVIOUS,
            side_icon,
            1.0,
            None,
            pal.on_surface,
            Action::Media(Control::Previous),
        );
    } else {
        let (pcx, pcy) = prev_rect.center();
        ui.p.icon(icons::SKIP_PREVIOUS, pcx, pcy, side_icon, 1.0, muted_fg);
    }

    // Center Play/Pause (prominent circular accent button with subtle hover glow).
    let play_rect = Rect::new(prev_rect.right() + inner_gap, cy - btn / 2.0, btn, btn);
    let play_glyph = if playing {
        icons::PAUSE
    } else {
        icons::PLAY_ARROW
    };
    if can_toggle {
        if ui.hovered(play_rect) {
            ui.p.glow(play_rect, btn / 2.0, pal.primary.with_alpha(0.42), 6.0);
        }
        ui.icon_button(
            play_rect,
            play_glyph,
            play_icon,
            1.0,
            Some(pal.primary),
            pal.on_primary,
            Action::Media(Control::PlayPause),
        );
    } else {
        ui.p.rect(
            play_rect,
            btn / 2.0,
            pal.surface_container_highest.with_alpha(0.45),
        );
        let (pcx, pcy) = play_rect.center();
        ui.p.icon(play_glyph, pcx, pcy, play_icon, 1.0, muted_fg);
    }

    // Next (frameless ghost icon button).
    let next_rect = Rect::new(
        play_rect.right() + inner_gap,
        cy - side_btn / 2.0,
        side_btn,
        side_btn,
    );
    if can_next {
        ui.icon_button(
            next_rect,
            icons::SKIP_NEXT,
            side_icon,
            1.0,
            None,
            pal.on_surface,
            Action::Media(Control::Next),
        );
    } else {
        let (ncx, ncy) = next_rect.center();
        ui.p.icon(icons::SKIP_NEXT, ncx, ncy, side_icon, 1.0, muted_fg);
    }

    // Collapse/expand toggle beside the capsule (clean ghost/subtle pill).
    let toggle_rect = Rect::new(
        capsule.right() + toggle_gap,
        cy - side_btn / 2.0,
        side_btn,
        side_btn,
    );
    let toggle_icon = (btn * 0.56).max(14.0);
    let (toggle_glyph, toggle_bg, toggle_fg) = if collapsed {
        (
            icons::MUSIC_NOTE,
            Some(pal.primary.with_alpha(0.14)),
            pal.primary,
        )
    } else {
        (icons::EXPAND_LESS, None, pal.on_surface_variant)
    };
    ui.icon_button(
        toggle_rect,
        toggle_glyph,
        toggle_icon,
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

/// Compact live-status badges drawn in the lyrics header (just left of the
/// playback controls) so camera/mic privacy alerts and running timers stay
/// visible while listening to music. Returns the horizontal width consumed.
fn live_header_badge(ui: &mut Ui, right_x: f32, cy: f32, row_h: f32) -> f32 {
    let t = *ui.t;
    let pal = *ui.pal;
    let gap = t.spacing.small * 0.65;
    let badge_h = (row_h * 0.84).clamp(20.0, 24.0);
    let icon_sz = (badge_h * 0.66).clamp(13.0, 16.0);
    let mut cursor = right_x;
    let mut used = 0.0;

    if let Some(countdown) = timer_label(ui.state.timer, ui.now) {
        let style = TextStyle::new((t.font.small * 0.92).max(11.0)).weight(600.0);
        let (tw, _) = ui.p.measure(&countdown, style);
        let pad_x = 7.0;
        let pill_w = pad_x * 2.0 + icon_sz + 4.0 + tw + 2.0;
        let pill = Rect::new(cursor - pill_w, cy - badge_h / 2.0, pill_w, badge_h);
        ui.p.rect(pill, badge_h / 2.0, pal.tertiary_container.with_alpha(0.65));
        ui.button(pill, badge_h / 2.0, pal.tertiary, Action::ToggleSession);
        ui.p.icon(
            icons::TIMER,
            pill.x + pad_x + icon_sz / 2.0,
            cy,
            icon_sz,
            1.0,
            pal.tertiary,
        );
        ui.p.text(
            &countdown,
            Rect::new(pill.x + pad_x + icon_sz + 4.0, pill.y, tw + 2.0, pill.h),
            style,
            pal.on_surface,
        );
        cursor -= pill_w + gap;
        used += pill_w + gap;
    }

    if let Some((dot_color, glyph)) = privacy_indicator(&ui.state.privacy) {
        let pulse = pulse_alpha(ui.state.started, ui.now);
        let pad_x = 7.0;
        let dot_r = 3.2;
        let pill_w = pad_x * 2.0 + dot_r * 2.0 + 5.0 + icon_sz;
        let pill = Rect::new(cursor - pill_w, cy - badge_h / 2.0, pill_w, badge_h);
        ui.p.rect(pill, badge_h / 2.0, dot_color.with_alpha(0.18));
        let dot_cx = pill.x + pad_x + dot_r;
        ui.p.circle(dot_cx, cy, dot_r + 2.0, dot_color.with_alpha(pulse * 0.25));
        ui.p.circle(dot_cx, cy, dot_r, dot_color.with_alpha(pulse));
        ui.p.icon(
            glyph,
            dot_cx + dot_r + 5.0 + icon_sz / 2.0,
            cy,
            icon_sz,
            1.0,
            dot_color,
        );
        used += pill_w + gap;
    }

    used
}

/// The title row: drag grip, wave + "title · artist", optional live status
/// badges, and playback + hide controls.
fn header(ui: &mut Ui, row: Rect) {
    let t = *ui.t;
    let pal = *ui.pal;
    let (_, cy) = row.center();
    let controls_w = controls_row(ui, row.right(), cy, false);
    let grip_w = grip(ui, row.x, cy);
    let gap = t.spacing.small;
    let badge_w = if has_live_status(ui.state, ui.now) {
        live_header_badge(ui, row.right() - controls_w - gap * 0.8, cy, row.h)
    } else {
        0.0
    };
    let left_start = row.x + grip_w + gap;
    let avail = (row.w - grip_w - controls_w - badge_w - gap * 2.5).max(0.0);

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
    if let Some((dot_color, _)) = privacy_indicator(&ui.state.privacy) {
        let pulse = pulse_alpha(ui.state.started, ui.now);
        let (dx, dy) = (rect.right() - 8.5, rect.y + 8.5);
        ui.p.circle(dx, dy, 5.5, dot_color.with_alpha(pulse * 0.28));
        ui.p.circle(dx, dy, 3.2, dot_color.with_alpha(pulse));
    }
}

/// Compact Dynamic Island capsule shown when lyrics are inactive but camera,
/// microphone, or a Pomodoro/countdown timer is active.
fn draw_live_capsule(ui: &mut Ui, rect: Rect) {
    let t = *ui.t;
    let pal = *ui.pal;
    let (_, cy) = rect.center();
    let pad = t.padding.medium;
    let gap = t.spacing.small * 0.75;
    let mut x = rect.x + pad;
    let grip_w = grip(ui, x, cy);
    x += grip_w + gap;

    let privacy = privacy_label(&ui.state.privacy);
    let timer = timer_label(ui.state.timer, ui.now);
    let icon_sz = (t.font.small * 1.25).clamp(15.0, 18.0);
    let right_limit = rect.right() - pad;

    // Reserve timer pill width on the right when a countdown is running so
    // both privacy and timer fit cleanly side-by-side without overlapping.
    let timer_style = TextStyle::new(t.font.small).weight(600.0);
    let timer_pill = timer.as_deref().map(|countdown| {
        let (tw, _) = ui.p.measure(countdown, timer_style);
        let pill_pad = 9.0;
        let pill_h = (rect.h - t.padding.small * 1.4).clamp(24.0, 30.0);
        let pill_w = pill_pad * 2.0 + icon_sz + 5.0 + tw + 2.0;
        let r = Rect::new(right_limit - pill_w, cy - pill_h / 2.0, pill_w, pill_h);
        (r, pill_pad, tw)
    });

    if let (Some(label), Some((dot_color, glyph))) =
        (privacy.as_deref(), privacy_indicator(&ui.state.privacy))
    {
        let pulse = pulse_alpha(ui.state.started, ui.now);
        let dot_r = 3.8;
        let dot_cx = x + dot_r;
        ui.p.circle(dot_cx, cy, dot_r + 2.5, dot_color.with_alpha(pulse * 0.28));
        ui.p.circle(dot_cx, cy, dot_r, dot_color.with_alpha(pulse));
        x = dot_cx + dot_r + gap * 0.7;

        let icon_cx = x + icon_sz / 2.0;
        ui.p.icon(glyph, icon_cx, cy, icon_sz, 1.0, dot_color);
        x += icon_sz + gap * 0.65;

        let text_right = match timer_pill {
            Some((tr, _, _)) => tr.x - gap * 1.6,
            None => right_limit,
        };
        let text_w = (text_right - x).max(0.0);
        if text_w > 8.0 {
            let style = TextStyle::new(t.font.small).weight(500.0);
            ui.p.text(
                label,
                Rect::new(x, rect.y, text_w, rect.h),
                style,
                pal.on_surface,
            );
        }

        if let Some((tr, _, _)) = timer_pill {
            let sep_x = tr.x - gap * 0.85;
            let sep_h = rect.h * 0.46;
            ui.p.rect(
                Rect::new(sep_x, cy - sep_h / 2.0, 1.5, sep_h),
                0.75,
                pal.outline.with_alpha(0.45),
            );
        }
    }

    if let (Some(countdown), Some((pill, pill_pad, tw))) = (timer.as_deref(), timer_pill) {
        let radius = pill.h / 2.0;
        ui.p.rect(pill, radius, pal.tertiary_container.with_alpha(0.65));
        ui.button(pill, radius, pal.tertiary, Action::ToggleSession);
        ui.p.icon(
            icons::TIMER,
            pill.x + pill_pad + icon_sz / 2.0,
            cy,
            icon_sz,
            1.0,
            pal.tertiary,
        );
        ui.p.text(
            countdown,
            Rect::new(pill.x + pill_pad + icon_sz + 5.0, pill.y, tw + 2.0, pill.h),
            timer_style,
            pal.on_surface,
        );
    }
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
    if !showing_lyrics(ui.config, ui.state) {
        draw_live_capsule(ui, rect);
        return;
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_live_status_is_false_when_idle() {
        let state = SystemState::default();
        assert!(!has_live_status(&state, Instant::now()));
    }

    #[test]
    fn has_live_status_is_true_when_privacy_active() {
        let mut state = SystemState::default();
        state.privacy.camera_apps.push("obs64".to_owned());
        assert!(has_live_status(&state, Instant::now()));
    }

    #[test]
    fn has_live_status_is_true_for_running_timer_and_false_when_expired() {
        let now = Instant::now();
        let mut state = SystemState {
            timer: Some(Countdown {
                ends: now + Duration::from_secs(90),
                total: Duration::from_secs(300),
            }),
            ..SystemState::default()
        };
        assert!(has_live_status(&state, now));

        state.timer = Some(Countdown {
            ends: now,
            total: Duration::from_secs(300),
        });
        assert!(!has_live_status(&state, now));
    }

    #[test]
    fn privacy_label_formats_camera_mic_and_combined_states() {
        assert_eq!(privacy_label(&PrivacyState::default()), None);

        let cam_only = PrivacyState {
            camera_apps: vec!["obs64".to_owned()],
            mic_apps: Vec::new(),
        };
        assert_eq!(privacy_label(&cam_only).as_deref(), Some("Cam · obs64"));

        let mic_only = PrivacyState {
            camera_apps: Vec::new(),
            mic_apps: vec!["Discord".to_owned()],
        };
        assert_eq!(privacy_label(&mic_only).as_deref(), Some("Mic · Discord"));

        let both = PrivacyState {
            camera_apps: vec!["obs64".to_owned()],
            mic_apps: vec!["Discord".to_owned()],
        };
        assert_eq!(privacy_label(&both).as_deref(), Some("Cam + Mic · obs64"));
    }

    #[test]
    fn timer_label_formats_mm_ss_and_hours() {
        let now = Instant::now();
        assert_eq!(timer_label(None, now), None);

        let expired = Countdown {
            ends: now,
            total: Duration::from_secs(60),
        };
        assert_eq!(timer_label(Some(expired), now), None);

        let five_min = Countdown {
            ends: now + Duration::from_secs(300),
            total: Duration::from_secs(300),
        };
        assert_eq!(timer_label(Some(five_min), now).as_deref(), Some("05:00"));

        let partial_sec = Countdown {
            ends: now + Duration::from_millis(59_200),
            total: Duration::from_secs(60),
        };
        assert_eq!(
            timer_label(Some(partial_sec), now).as_deref(),
            Some("01:00")
        );

        let over_hour = Countdown {
            ends: now + Duration::from_secs(3723),
            total: Duration::from_secs(3723),
        };
        assert_eq!(
            timer_label(Some(over_hour), now).as_deref(),
            Some("1:02:03")
        );
    }
}
