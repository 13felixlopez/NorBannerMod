//! The drawer at the top of the screen: who is signed in and for how long,
//! a large clock, the month, resource meters and what is playing.
//!
//! ```text
//! ┌──────────────────────────────────────┬─────────┐
//! │ user · uptime                        │         │
//! ├────────┬────────────────┬────────────┤  media  │
//! │ clock  │    calendar    │ resources  │         │
//! └────────┴────────────────┴────────────┴─────────┘
//! ```

use std::{
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

use norbanner_core::{calendar, geom::Rect};
use norbanner_shell::sysinfo::format_bytes;

use crate::{
    actions::Action,
    icons,
    media::Control,
    render::paint::TextStyle,
    state::{self, format_date},
    strings::{text, word},
    ui::{Ctx, Ui},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Dashboard,
    Media,
    Performance,
    Weather,
    Workspaces,
}

impl Page {
    pub const ALL: [Self; 5] = [
        Self::Dashboard,
        Self::Media,
        Self::Performance,
        Self::Weather,
        Self::Workspaces,
    ];

    fn index(self) -> usize {
        match self {
            Self::Dashboard => 0,
            Self::Media => 1,
            Self::Performance => 2,
            Self::Weather => 3,
            Self::Workspaces => 4,
        }
    }

    fn section(self) -> Section {
        match self {
            Self::Dashboard => Section {
                id: "dashboard",
                title: "tab_dashboard",
                #[allow(dead_code)]
                icon: icons::SCHEDULE,
                draw: dashboard_page,
            },
            Self::Media => Section {
                id: "media",
                title: "tab_media",
                icon: icons::MUSIC_NOTE,
                draw: |ui, area, _| media_page(ui, area),
            },
            Self::Performance => Section {
                id: "performance",
                title: "tab_performance",
                icon: icons::MEMORY,
                draw: |ui, area, dash| resources_card(ui, area, dash),
            },
            Self::Weather => Section {
                id: "weather",
                title: "tab_weather",
                icon: icons::WATER_DROP,
                draw: |ui, area, _| weather_tab(ui, area),
            },
            Self::Workspaces => Section {
                id: "workspaces",
                title: "tab_workspaces",
                icon: icons::APPS,
                draw: |ui, area, _| workspaces_page(ui, area),
            },
        }
    }
}

/// A dashboard section's stable identity, localized title, optional icon,
/// and body renderer. Kept separate from Settings persistence so existing
/// configurations and tab navigation remain unchanged in this part.
struct Section {
    id: &'static str,
    title: &'static str,
    #[allow(dead_code)]
    icon: char,
    draw: fn(&mut Ui, Rect, &DashState),
}

/// Shared dashboard geometry and motion. Values are logical pixels before
/// the dashboard density scale is applied.
mod theme {
    pub const TAB_INSET: f32 = 3.0;
    pub const TAB_WIDTH_EM: f32 = 7.5;
    pub const TAB_HEIGHT_EM: f32 = 2.6;
    pub const TAB_SLIDE_SECONDS: f32 = 0.28;
    pub const CALENDAR_SLIDE_SECONDS: f32 = 0.26;
    pub const UPTIME_REFRESH: std::time::Duration = std::time::Duration::from_secs(60);
    pub const PROFILE_AVATAR_HEIGHT: f32 = 64.0;
    pub const CALENDAR_WEEKDAY_WIDTH: f32 = 0.72;
    pub const CALENDAR_MUTED_ALPHA: f32 = 0.46;
    pub const CALENDAR_MONTH_HEADER_EM: f32 = 2.0;
    pub const CALENDAR_BUTTON_EM: f32 = 0.9;
    pub const CALENDAR_WEEKDAY_ROW_EM: f32 = 0.8;
    pub const CALENDAR_ROWS: f32 = 6.0;
    pub const TODAY_MARKER_DIAMETER: f32 = 0.92;
    // Caelestia's DefaultSpatial animation token is 500 ms with the
    // expressiveDefaultSpatial cubic-bezier (0.38, 1.21, 0.22, 1).
    pub const PERFORMANCE_TWEEN_SECONDS: f32 = 0.5;
    pub const PERFORMANCE_BAR_WIDTH_EM: f32 = 1.25;
    pub const PERFORMANCE_MIN_FILL_EM: f32 = 0.7;
    pub const PERFORMANCE_MEMORY_WARNING: f32 = 0.85;
    pub const PERFORMANCE_STORAGE_WARNING: f32 = 0.9;
    pub const WINDOW_WIDTH: [f32; 5] = [1.0, 0.92, 0.90, 0.90, 0.94];
    pub const WINDOW_HEIGHT: [f32; 5] = [1.0, 0.96, 0.95, 0.98, 0.96];
}

#[derive(Default)]
pub struct DashState {
    /// Months away from the current one the calendar shows.
    pub month_offset: i32,
    /// The category shown in the dashboard.
    pub page: Page,
    previous_page: Option<Page>,
    page_changed: Option<Instant>,
    calendar_offset_seen: std::cell::Cell<i32>,
    calendar_changed: std::cell::Cell<Option<Instant>>,
    calendar_direction: std::cell::Cell<f32>,
    performance_tween: std::cell::Cell<PerformanceTween>,
}

#[derive(Clone, Copy, Debug, Default)]
struct PerformanceTween {
    from: [Option<f32>; 3],
    target: [Option<f32>; 3],
    started: Option<Instant>,
}

impl PerformanceTween {
    fn values(self, now: Instant) -> [Option<f32>; 3] {
        let Some(started) = self.started else {
            return self.target;
        };
        let progress = (now.saturating_duration_since(started).as_secs_f32()
            / theme::PERFORMANCE_TWEEN_SECONDS)
            .clamp(0.0, 1.0);
        let eased = expressive_default_spatial(progress);
        std::array::from_fn(|i| match (self.from[i], self.target[i]) {
            (Some(from), Some(target)) => Some(from + (target - from) * eased),
            (None, Some(target)) => Some(target * eased),
            (Some(from), None) => Some(from * (1.0 - eased)),
            (None, None) => None,
        })
    }

    fn animating(self, now: Instant) -> bool {
        self.started.is_some_and(|started| {
            now.saturating_duration_since(started)
                < Duration::from_secs_f32(theme::PERFORMANCE_TWEEN_SECONDS)
        })
    }
}

fn expressive_default_spatial(progress: f32) -> f32 {
    fn cubic(t: f32, p1: f32, p2: f32) -> f32 {
        let inverse = 1.0 - t;
        3.0 * inverse * inverse * t * p1 + 3.0 * inverse * t * t * p2 + t * t * t
    }

    // Invert the curve's x component before evaluating y, as CSS/QML's
    // cubic-bezier timing function does.
    let mut low = 0.0;
    let mut high = 1.0;
    for _ in 0..16 {
        let middle = (low + high) * 0.5;
        if cubic(middle, 0.38, 0.22) < progress {
            low = middle;
        } else {
            high = middle;
        }
    }
    cubic((low + high) * 0.5, 1.21, 1.0)
}

impl DashState {
    pub fn select(&mut self, page: Page, now: Instant) {
        if page == self.page {
            return;
        }
        self.previous_page = Some(self.page);
        self.page = page;
        self.page_changed = Some(now);
    }

    pub fn animating(&self, now: Instant) -> bool {
        let page = self.page_changed.is_some_and(|changed| {
            now.saturating_duration_since(changed)
                < std::time::Duration::from_secs_f32(theme::TAB_SLIDE_SECONDS)
        });
        let (progress, _) = self.calendar_transition(now);
        let performance = matches!(self.page, Page::Dashboard | Page::Performance)
            && self.performance_tween.get().animating(now);
        page || progress < 1.0 || performance
    }

    fn performance_values(&self, target: [Option<f32>; 3], now: Instant) -> [Option<f32>; 3] {
        let mut tween = self.performance_tween.get();
        if tween.target != target {
            let current = tween.values(now);
            tween = PerformanceTween {
                from: current,
                target,
                started: Some(now),
            };
            self.performance_tween.set(tween);
        }
        tween.values(now)
    }

    fn transition(&self, now: Instant) -> (f32, f32) {
        let Some(changed) = self.page_changed else {
            return (1.0, 0.0);
        };
        let elapsed = now.saturating_duration_since(changed).as_secs_f32();
        let progress = (elapsed / theme::TAB_SLIDE_SECONDS).clamp(0.0, 1.0);
        // Material's emphasized deceleration, approximated with a smooth
        // cubic curve for this renderer's frame-by-frame animation model.
        let eased = 1.0 - (1.0 - progress).powi(3);
        let from = self.previous_page.unwrap_or(self.page).index() as i32;
        let direction = (self.page.index() as i32 - from).signum() as f32;
        (eased, direction)
    }

    fn calendar_transition(&self, now: Instant) -> (f32, f32) {
        let previous = self.calendar_offset_seen.get();
        if previous != self.month_offset {
            self.calendar_offset_seen.set(self.month_offset);
            self.calendar_direction
                .set((self.month_offset - previous).signum() as f32);
            self.calendar_changed.set(Some(now));
        }
        let Some(changed) = self.calendar_changed.get() else {
            return (1.0, 0.0);
        };
        let progress = (now.saturating_duration_since(changed).as_secs_f32()
            / theme::CALENDAR_SLIDE_SECONDS)
            .clamp(0.0, 1.0);
        (
            1.0 - (1.0 - progress).powi(3),
            self.calendar_direction.get(),
        )
    }
}

struct Layout {
    user_h: f32,
    row_h: f32,
    date_w: f32,
    calendar_w: f32,
    resources_w: f32,
    media_w: f32,
}

fn layout(ui: &Ctx) -> Layout {
    let t = ui.t;
    let cell = t.font.normal * 2.2;
    // Base the compact clock column on the widest abbreviated weekday in
    // the user's locale, so even long native abbreviations fit cleanly.
    static WEEKDAY_ABBREVIATION_CHARS: OnceLock<usize> = OnceLock::new();
    let weekday_chars = *WEEKDAY_ABBREVIATION_CHARS.get_or_init(|| {
        (0..7)
            .map(|day| format_date(2023, 1, day + 1, "ddd").chars().count())
            .max()
            .unwrap_or(2)
    }) as f32;
    let date_w = t
        .dash_date_width
        .max(weekday_chars * t.font.normal * theme::CALENDAR_WEEKDAY_WIDTH + t.padding.large * 2.0);
    // The cover style wants room: the song takes more width and the
    // meters slim down to make it.
    let front = ui.config.dashboard.media_style != "classic";
    let media = if front {
        t.dash_media_width * 1.45
    } else {
        t.dash_media_width
    };
    Layout {
        user_h: theme::PROFILE_AVATAR_HEIGHT + t.padding.large * 2.0,
        row_h: cell * 7.0 + t.font.large * 2.0 + t.padding.large * 2.0,
        date_w,
        calendar_w: cell * 7.0 + t.padding.large * 2.0,
        resources_w: t.font.normal * 11.0 + t.padding.large * 2.0,
        media_w: media,
    }
}

/// The drawer's natural size.
pub fn size(ui: &Ctx) -> (f32, f32) {
    let t = ui.t;
    let l = layout(ui);
    let gap = t.spacing.medium;
    let left = l.date_w + l.calendar_w + l.resources_w + gap * 2.0;
    let w = left + gap + l.media_w + t.padding.large * 2.0;
    let h = l.user_h + gap + l.row_h + t.padding.large * 2.0;
    (w, h)
}

/// The drawer's current size, interpolated between the old and new section
/// so the outer window follows the content transition without a jump.
pub fn animated_size(ui: &Ctx, dash: &DashState, now: Instant) -> (f32, f32) {
    let current = size(ui);
    let Some(previous) = dash.previous_page else {
        return current;
    };
    let (progress, _) = dash.transition(now);
    let base = size_for_page(ui, previous);
    let target = size_for_page(ui, dash.page);
    (
        base.0 + (target.0 - base.0) * progress,
        base.1 + (target.1 - base.1) * progress,
    )
}

fn size_for_page(ui: &Ctx, page: Page) -> (f32, f32) {
    let (w, h) = size(ui);
    let i = page.index();
    (w * theme::WINDOW_WIDTH[i], h * theme::WINDOW_HEIGHT[i])
}

pub fn draw(ui: &mut Ui, rect: Rect, dash: &DashState) {
    let t = *ui.t;
    let gap = t.spacing.medium;
    let area = rect.inset(t.padding.large);
    tabs(ui, (area.x, area.y), dash);
    let head = tabs_height(&t);
    let body = Rect::new(area.x, area.y + head + gap, area.w, area.h - head - gap);
    let (progress, direction) = dash.transition(ui.now);
    let before = ui.p.opacity;
    ui.p.opacity *= progress;
    let body = Rect::new(
        body.x + direction * (1.0 - progress) * t.spacing.large_increased,
        body.y,
        body.w,
        body.h,
    );
    (dash.page.section().draw)(ui, body, dash);
    ui.p.opacity = before;
}

/// Height of the tab switch.
fn tabs_height(t: &crate::tokens::Tokens) -> f32 {
    t.font.normal * theme::TAB_HEIGHT_EM
}

/// Width of one tab of the switch.
fn tab_width(t: &crate::tokens::Tokens) -> f32 {
    t.font.normal * theme::TAB_WIDTH_EM
}

fn tabs_width(t: &crate::tokens::Tokens) -> f32 {
    tab_width(t) * Page::ALL.len() as f32 + theme::TAB_INSET * 2.0
}

/// The category switch: the open page is filled and the rest are a click away.
fn tabs(ui: &mut Ui, at: (f32, f32), dash: &DashState) {
    let t = *ui.t;
    let pal = *ui.pal;
    let track = Rect::new(at.0, at.1, tabs_width(&t), tabs_height(&t));
    ui.p.rect(track, track.h / 2.0, pal.surface_container_high);
    let pill_index = if let Some(previous) = dash.previous_page {
        let (progress, _) = dash.transition(ui.now);
        let from = previous.index() as f32;
        from + (dash.page.index() as f32 - from) * progress
    } else {
        dash.page.index() as f32
    };
    let pill = Rect::new(
        track.x + theme::TAB_INSET + tab_width(&t) * pill_index,
        track.y + theme::TAB_INSET,
        tab_width(&t),
        track.h - theme::TAB_INSET * 2.0,
    );
    ui.p.rect(pill, pill.h / 2.0, pal.secondary_container);
    for (i, page) in Page::ALL.into_iter().enumerate() {
        let pill = Rect::new(
            track.x + theme::TAB_INSET + tab_width(&t) * i as f32,
            track.y + theme::TAB_INSET,
            tab_width(&t),
            track.h - theme::TAB_INSET * 2.0,
        );
        let section = page.section();
        let open = section.id == dash.page.section().id;
        if !open {
            ui.button(
                pill,
                pill.h / 2.0,
                pal.on_surface,
                Action::DashboardPage(page),
            );
        }
        if open {
            ui.click(pill, Action::DashboardPage(page));
        }
        ui.p.text(
            word(section.title),
            pill,
            TextStyle::new(t.font.normal).weight(600.0).center(),
            if open {
                pal.on_secondary_container
            } else {
                pal.on_surface_variant
            },
        );
    }
}

/// The weather category: a refresh button over the weather page.
fn weather_tab(ui: &mut Ui, area: Rect) {
    let t = *ui.t;
    let pal = *ui.pal;
    let gap = t.spacing.medium;
    let head = tabs_height(&t);
    ui.icon_button(
        Rect::new(area.right() - head, area.y, head, head),
        icons::CACHED,
        t.icon.medium,
        0.0,
        Some(pal.surface_container_high),
        pal.on_surface_variant,
        Action::RefreshWeather,
    );
    let body = Rect::new(area.x, area.y + head + gap, area.w, area.h - head - gap);
    super::weather::page(ui, body);
}

fn dashboard_page(ui: &mut Ui, area: Rect, dash: &DashState) {
    let t = *ui.t;
    let l = layout(&ui.ctx());
    let gap = t.spacing.medium;
    let media_x = area.right() - l.media_w;
    let main_w = media_x - gap - area.x;
    let user = Rect::new(area.x, area.y, main_w, l.user_h);
    let row_y = area.y + l.user_h + gap;
    let row_h = area.bottom() - row_y;
    let date = Rect::new(area.x, row_y, l.date_w, row_h);
    let calendar_x = date.right() + gap;
    let calendar = Rect::new(calendar_x, row_y, l.calendar_w, row_h);
    let resources_x = calendar.right() + gap;
    let resources = Rect::new(resources_x, row_y, media_x - gap - resources_x, row_h);
    let media = Rect::new(media_x, area.y, l.media_w, area.h);
    user_card(ui, user);
    date_card(ui, date);
    calendar_card(ui, calendar, dash);
    short_resources(ui, resources, dash);
    dashboard_media(ui, media);
}

fn media_page(ui: &mut Ui, area: Rect) {
    media_card(ui, area);
}

/// A compact, animated resource summary beside the calendar, following the
/// dashboard's small circular system indicators rather than duplicating the
/// taller Performance page.
fn short_resources(ui: &mut Ui, rect: Rect, dash: &DashState) {
    let t = *ui.t;
    let pal = *ui.pal;
    ui.card(rect, t.rounding.large);
    let usage = ui.state.usage;
    let targets = [
        usage.cpu_available.then_some(usage.cpu.clamp(0.0, 1.0)),
        (usage.memory_total > 0).then_some(usage.memory().clamp(0.0, 1.0)),
        (usage.disk_total > 0).then_some(usage.disk().clamp(0.0, 1.0)),
    ];
    let values = dash.performance_values(targets, ui.now);
    let labels = [text().cpu, text().memory, text().storage];
    let details = [
        String::new(),
        usage_pair_short(usage.memory_used, usage.memory_total),
        usage_pair_short(usage.disk_used, usage.disk_total),
    ];
    let accents = [pal.primary, pal.secondary, pal.tertiary];
    let area = rect.inset(t.padding.small);
    let gap = t.spacing.small;
    let row_h = (area.h - gap * 2.0) / 3.0;
    let ring = (row_h * 0.58).min(area.w * 0.24).max(t.icon.small * 1.7);
    let stroke = (ring * 0.105).max(2.0);
    for i in 0..3 {
        let row = Rect::new(area.x, area.y + (row_h + gap) * i as f32, area.w, row_h);
        ui.p.rect(row, t.rounding.medium, pal.surface_container_high);
        let (cx, cy) = (row.x + t.padding.medium + ring / 2.0, row.center().1);
        let radius = (ring - stroke) / 2.0;
        ui.p.arc(
            cx,
            cy,
            radius,
            0.0,
            std::f32::consts::TAU,
            stroke,
            pal.on_surface.with_alpha(0.12),
        );
        if let Some(value) = values[i] {
            ui.p.arc(
                cx,
                cy,
                radius,
                0.0,
                std::f32::consts::TAU * value.clamp(0.0, 1.0),
                stroke,
                accents[i],
            );
        }
        let percent = targets[i].map_or_else(|| "—".to_string(), |v| format!("{:.0}%", v * 100.0));
        ui.p.text(
            &percent,
            Rect::new(cx - ring / 2.0, row.y, ring, row.h),
            TextStyle::new(t.font.smaller).weight(600.0).center(),
            accents[i],
        );
        let text_x = row.x + t.padding.medium + ring + t.spacing.small;
        let text_w = (row.right() - t.padding.small - text_x).max(1.0);
        let label_h = t.font.normal * 1.25;
        let detail_h = t.font.smaller * 1.3;
        let group_h = label_h + if details[i].is_empty() { 0.0 } else { detail_h };
        let y = row.y + (row.h - group_h) / 2.0;
        ui.p.text(
            labels[i],
            Rect::new(text_x, y, text_w, label_h),
            TextStyle::new(t.font.normal).weight(500.0),
            pal.on_surface,
        );
        if !details[i].is_empty() {
            ui.p.text(
                &details[i],
                Rect::new(text_x, y + label_h, text_w, detail_h),
                TextStyle::new(t.font.smaller),
                pal.on_surface_variant,
            );
        }
    }
}

fn usage_pair_short(used: u64, total: u64) -> String {
    if total == 0 {
        "—".to_string()
    } else {
        format!("{} / {}", format_bytes(used), format_bytes(total))
    }
}

/// The main dashboard's music card: square cover, concise metadata, a
/// Caelestia-style animated progress arc, and transport controls.
fn dashboard_media(ui: &mut Ui, rect: Rect) {
    let t = *ui.t;
    let pal = *ui.pal;
    let radius = t.rounding.extra_large * 1.5;
    ui.card(rect, radius);
    let area = rect.inset(t.padding.large);
    let track = ui.state.media.as_ref();
    let accent = ui.state.cover_color.unwrap_or(pal.primary);
    let cover = (area.w - t.padding.large * 2.0)
        .min(area.h * 0.53)
        .min(t.dash_cover * 1.6)
        .max(1.0);
    let cx = area.center().0;
    let cover_y = area.y + t.padding.medium + cover / 2.0;
    let ring_w = (t.padding.small * 0.45).max(2.0);
    let ring_r = cover / 2.0 + ring_w + t.spacing.extra_small;
    ui.p.arc(
        cx,
        cover_y,
        ring_r,
        0.0,
        std::f32::consts::TAU,
        ring_w,
        pal.on_surface.with_alpha(0.12),
    );
    if let Some(timeline) = track.and_then(|track| track.timeline) {
        let progress = if timeline.duration.is_zero() {
            0.0
        } else {
            timeline.position_at(ui.now).as_secs_f32() / timeline.duration.as_secs_f32()
        }
        .clamp(0.0, 1.0);
        if progress > 0.0 {
            ui.p.arc(
                cx,
                cover_y,
                ring_r,
                0.0,
                std::f32::consts::TAU * progress,
                ring_w,
                accent,
            );
        }
    }
    let cover_rect = Rect::new(cx - cover / 2.0, cover_y - cover / 2.0, cover, cover);
    if let Some(artwork) = track.and_then(|track| track.artwork.as_ref()) {
        ui.p.image(
            state::image_key(&format!(
                "dashboard-mini-cover:{}:{}",
                track.map_or("", |track| track.title.as_str()),
                artwork.width
            )),
            artwork,
            cover_rect,
            t.rounding.large,
        );
        ui.click(cover_rect, Action::OpenPlayer);
    } else {
        ui.p.rect(cover_rect, t.rounding.large, accent.with_alpha(0.18));
        ui.p.icon(
            icons::MUSIC_NOTE,
            cx,
            cover_y,
            cover * 0.32,
            1.0,
            pal.on_surface_variant.with_alpha(0.7),
        );
    }

    let text_w = area.w - t.padding.small * 2.0;
    let title_y = cover_rect.bottom() + t.spacing.medium + ring_w;
    let title_h = t.font.normal * 1.45;
    let artist_h = t.font.smaller * 1.35;
    let title = track.map_or_else(
        || text().nothing_playing.to_string(),
        |track| track.title.clone(),
    );
    let artist = track.map_or_else(String::new, |track| {
        if track.artist.is_empty() {
            text().unknown_artist.to_string()
        } else {
            track.artist.clone()
        }
    });
    ui.p.text(
        &title,
        Rect::new(area.x + t.padding.small, title_y, text_w, title_h),
        TextStyle::new(t.font.normal).weight(600.0).center(),
        if track.is_some() {
            pal.on_surface
        } else {
            pal.on_surface_variant
        },
    );
    let mut progress_y = title_y + title_h;
    if !artist.is_empty() {
        ui.p.text(
            &artist,
            Rect::new(area.x + t.padding.small, progress_y, text_w, artist_h),
            TextStyle::new(t.font.smaller).center(),
            pal.on_surface_variant,
        );
        progress_y += artist_h;
    }
    if let Some(timeline) = track.and_then(|track| track.timeline) {
        let elapsed = timeline.position_at(ui.now).as_secs_f32();
        let duration = timeline.duration.as_secs_f32();
        let clock = |seconds: f32| {
            format!(
                "{:02}:{:02}",
                seconds.max(0.0) as u64 / 60,
                seconds.max(0.0) as u64 % 60
            )
        };
        let time_w = t.font.smaller * 3.8;
        let time_y = progress_y + t.spacing.extra_small;
        ui.p.text(
            &clock(elapsed),
            Rect::new(
                area.x + t.padding.small,
                time_y,
                time_w,
                t.font.smaller * 1.3,
            ),
            TextStyle::new(t.font.smaller),
            pal.on_surface_variant,
        );
        ui.p.text(
            &clock(duration),
            Rect::new(
                area.right() - time_w - t.padding.small,
                time_y,
                time_w,
                t.font.smaller * 1.3,
            ),
            TextStyle::new(t.font.smaller).center(),
            pal.on_surface_variant,
        );
        let bar_y = time_y + t.font.smaller * 1.3 + t.spacing.extra_small;
        let bar = Rect::new(
            area.x + t.padding.small,
            bar_y,
            (area.w - t.padding.small * 2.0).max(1.0),
            t.dash_progress * 0.4,
        );
        ui.p.rect(bar, bar.h / 2.0, pal.on_surface.with_alpha(0.14));
        if duration > 0.0 {
            ui.p.rect(
                Rect::new(
                    bar.x,
                    bar.y,
                    (bar.w * (elapsed / duration).clamp(0.0, 1.0)).max(bar.h),
                    bar.h,
                ),
                bar.h / 2.0,
                accent,
            );
        }
    }

    let button = (t.icon.medium + t.padding.small * 1.6).min(area.w * 0.24);
    let row_w = button * 3.0 + t.spacing.small * 2.0;
    let buttons_y = area.bottom() - button;
    let controls = [
        (
            icons::SKIP_PREVIOUS,
            Control::Previous,
            track.is_some_and(|t| t.previous),
        ),
        (
            if track.is_some_and(|t| t.playing) {
                icons::PAUSE
            } else {
                icons::PLAY_ARROW
            },
            Control::PlayPause,
            track.is_some_and(|t| t.toggle),
        ),
        (
            icons::SKIP_NEXT,
            Control::Next,
            track.is_some_and(|t| t.next),
        ),
    ];
    let mut x = cx - row_w / 2.0;
    for (glyph, control, enabled) in controls {
        let button_rect = Rect::new(x, buttons_y, button, button);
        let filled = control == Control::PlayPause && enabled;
        if enabled {
            ui.icon_button(
                button_rect,
                glyph,
                t.icon.medium,
                1.0,
                filled.then_some(accent),
                if filled {
                    pal.on_primary
                } else {
                    pal.on_surface_variant
                },
                Action::Media(control),
            );
        } else {
            let (x, y) = button_rect.center();
            ui.p.icon(glyph, x, y, t.icon.medium, 1.0, pal.outline);
        }
        x += button + t.spacing.small;
    }
}

fn workspaces_page(ui: &mut Ui, area: Rect) {
    let t = *ui.t;
    let pal = *ui.pal;
    ui.card(area, t.rounding.extra_large);
    let visible: Vec<usize> = ui
        .state
        .desktop_apps
        .iter()
        .enumerate()
        .filter_map(|(i, apps)| (!apps.is_empty()).then_some(i))
        .collect();
    if visible.is_empty() {
        ui.p.text(
            word("workspaces_empty"),
            area,
            TextStyle::new(t.font.normal).center(),
            pal.on_surface_variant,
        );
        return;
    }
    let gap = t.spacing.medium;
    let count = visible.len().min(5);
    let card_w = (area.w - gap * (count - 1) as f32) / count as f32;
    let current = ui.state.desktops.current;
    for (column, index) in visible.into_iter().take(count).enumerate() {
        let card = Rect::new(
            area.x + column as f32 * (card_w + gap),
            area.y,
            card_w,
            area.h,
        );
        let selected = index == current;
        ui.p.rect(
            card.inset(t.padding.medium),
            t.rounding.large,
            if selected {
                pal.secondary_container
            } else {
                pal.surface_container_high
            },
        );
        ui.click(card, Action::StepDesktop(index as i32 - current as i32));
        ui.p.text(
            &format!("{} {}", word("workspace"), index + 1),
            Rect::new(
                card.x + t.padding.large,
                card.y + t.padding.large,
                card.w - t.padding.large * 2.0,
                t.font.normal * 2.0,
            ),
            TextStyle::new(t.font.normal).weight(600.0).center(),
            if selected {
                pal.on_secondary_container
            } else {
                pal.on_surface
            },
        );
        let apps = ui
            .state
            .desktop_apps
            .get(index)
            .cloned()
            .unwrap_or_default();
        let icon = t.icon.large * 1.4;
        let cols = ((card.w - t.padding.large * 2.0) / (icon + t.spacing.medium))
            .floor()
            .max(1.0) as usize;
        for (n, app) in apps.into_iter().enumerate() {
            let col = n % cols;
            let row = n / cols;
            let x = card.x + t.padding.large + col as f32 * (icon + t.spacing.medium);
            let y = card.y
                + t.padding.large * 2.0
                + t.font.normal * 2.0
                + row as f32 * (icon + t.spacing.medium);
            let tile = Rect::new(x, y, icon, icon);
            let action = if app.windows.is_empty() {
                Action::Launch(app.app_id.clone())
            } else {
                Action::ActivateApp {
                    desktop: index,
                    windows: app.windows,
                }
            };
            ui.button(tile, t.rounding.medium, pal.on_surface, action);
            if let Some(image) = ui.state.icons.get(&app.app_id) {
                ui.p.image_fit(
                    state::image_key(&app.app_id),
                    &image,
                    tile.inset(t.padding.small),
                );
            } else {
                let (cx, cy) = tile.center();
                ui.p.circle(cx, cy, icon * 0.18, pal.outline);
            }
        }
    }
}

fn user_card(ui: &mut Ui, rect: Rect) {
    let t = *ui.t;
    let pal = *ui.pal;
    ui.card(rect, t.rounding.extra_large);
    let side = rect.h - t.padding.large * 2.0;
    let avatar = Rect::new(
        rect.x + t.padding.large,
        rect.y + t.padding.large,
        side,
        side,
    );
    if let Some(image) = ui.state.avatar.clone() {
        ui.p.image(state::image_key("avatar"), &image, avatar, side / 2.0);
    } else {
        ui.p.circle(
            avatar.x + side / 2.0,
            avatar.y + side / 2.0,
            side / 2.0,
            pal.primary_container,
        );
        ui.p.icon(
            icons::ACCOUNT_CIRCLE,
            avatar.x + side / 2.0,
            avatar.y + side / 2.0,
            side * 0.7,
            1.0,
            pal.on_primary_container,
        );
    }
    let x = avatar.right() + t.spacing.large;
    let w = rect.right() - x - t.padding.large * 2.0;
    let name = ui.state.user_name.clone();
    let name_h = t.font.large * 1.5;
    let uptime_h = t.font.normal * 1.5;
    let group_h = name_h + t.spacing.small + uptime_h;
    let group_y = rect.y + (rect.h - group_h) / 2.0;
    ui.p.text(
        &name,
        Rect::new(x, group_y, w, name_h),
        TextStyle::new(t.font.large).weight(500.0),
        pal.on_surface,
    );
    let uptime = format_uptime(cached_uptime(ui.now));
    let line = Rect::new(x, group_y + name_h + t.spacing.small, w, uptime_h);
    ui.p.icon(
        icons::SCHEDULE,
        line.x + t.icon.small / 2.0,
        line.y + line.h / 2.0,
        t.icon.small,
        0.0,
        pal.tertiary,
    );
    ui.p.text(
        &format!("{} {uptime}", text().up_for),
        Rect::new(
            line.x + t.icon.small + t.spacing.small,
            line.y,
            line.w - t.icon.small - t.spacing.small,
            line.h,
        ),
        TextStyle::new(t.font.normal),
        pal.on_surface_variant,
    );
}

fn cached_uptime(now: Instant) -> Duration {
    static CACHE: OnceLock<Mutex<Option<(Instant, Duration)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    let Ok(mut cached) = cache.lock() else {
        return norbanner_shell::sysinfo::uptime();
    };
    if let Some((sampled, uptime)) = *cached
        && now.saturating_duration_since(sampled) < theme::UPTIME_REFRESH
    {
        return uptime;
    }
    let uptime = norbanner_shell::sysinfo::uptime();
    *cached = Some((now, uptime));
    uptime
}

fn format_uptime(uptime: std::time::Duration) -> String {
    let s = text();
    let minutes = uptime.as_secs() / 60;
    let (days, hours, mins) = (minutes / 1440, (minutes / 60) % 24, minutes % 60);
    let unit = |n: u64, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    if days > 0 {
        format!(
            "{}, {}",
            unit(days, s.day, s.days),
            unit(hours, s.hour, s.hours)
        )
    } else if hours > 0 {
        format!(
            "{}, {}",
            unit(hours, s.hour, s.hours),
            unit(mins, s.minute, s.minutes)
        )
    } else {
        unit(mins, s.minute, s.minutes)
    }
}

fn date_card(ui: &mut Ui, rect: Rect) {
    let t = *ui.t;
    let pal = *ui.pal;
    ui.card(rect, t.rounding.large);
    ui.click(rect, Action::OpenDateSettings);
    let clock = ui.state.clock;
    let twelve = ui.config.services.use_twelve_hour_clock;
    let big = TextStyle::new(t.font.extra_large * 1.25)
        .weight(600.0)
        .center();
    let line = big.size * 1.2;
    let total = line * 2.0 + t.font.normal * 1.6 + t.font.normal * 1.4 + t.spacing.small * 2.0;
    let mut y = rect.y + (rect.h - total) / 2.0;
    ui.p.text(
        &clock.hour_text(twelve),
        Rect::new(rect.x, y, rect.w, line),
        big,
        pal.secondary,
    );
    y += line;
    ui.p.text(
        "•••",
        Rect::new(rect.x, y - line * 0.25, rect.w, line * 0.5),
        TextStyle::new(t.font.small).center(),
        pal.primary,
    );
    ui.p.text(
        &format!("{:02}", clock.minute),
        Rect::new(rect.x, y, rect.w, line),
        big,
        pal.secondary,
    );
    y += line + t.spacing.small;
    let weekday = format_date(clock.year, clock.month, clock.day, "ddd");
    let day = format_date(clock.year, clock.month, clock.day, "d MMM");
    let weekday_font = t.font.normal.min(
        (rect.w / (weekday.chars().count().max(1) as f32 * theme::CALENDAR_WEEKDAY_WIDTH))
            .max(t.font.small),
    );
    ui.p.text(
        &weekday,
        Rect::new(rect.x, y, rect.w, t.font.normal * 1.6),
        TextStyle::new(weekday_font).weight(500.0).center(),
        pal.tertiary,
    );
    y += t.font.normal * 1.6;
    ui.p.text(
        &day,
        Rect::new(rect.x, y, rect.w, t.font.normal * 1.4),
        TextStyle::new(t.font.smaller).center(),
        pal.on_surface_variant,
    );
}

fn calendar_card(ui: &mut Ui, rect: Rect, dash: &DashState) {
    let t = *ui.t;
    let pal = *ui.pal;
    ui.card(rect, t.rounding.extra_large);
    let today = ui.state.clock;
    let (year, month) = calendar::add_months(today.year, today.month, dash.month_offset);
    let area = rect.inset(t.padding.large);
    ui.scroll(rect, Action::CalendarMonth(0));
    let (month_progress, month_direction) = dash.calendar_transition(ui.now);

    // Header: month name between previous/next buttons.
    let header_h = t.font.large * theme::CALENDAR_MONTH_HEADER_EM;
    let title = format_date(year, month, 1, "MMMM yyyy");
    let button = header_h * theme::CALENDAR_BUTTON_EM;
    ui.icon_button(
        Rect::new(area.x, area.y + (header_h - button) / 2.0, button, button),
        icons::CHEVRON_LEFT,
        t.icon.medium,
        0.0,
        None,
        pal.tertiary,
        Action::CalendarMonth(-1),
    );
    ui.icon_button(
        Rect::new(
            area.right() - button,
            area.y + (header_h - button) / 2.0,
            button,
            button,
        ),
        icons::CHEVRON_RIGHT,
        t.icon.medium,
        0.0,
        None,
        pal.tertiary,
        Action::CalendarMonth(1),
    );
    let title_rect = Rect::new(area.x + button, area.y, area.w - button * 2.0, header_h);
    let month_slide = month_direction * (1.0 - month_progress) * t.spacing.large_increased;
    ui.p.clip(area);
    let opacity = ui.p.opacity;
    ui.p.opacity *= month_progress;
    ui.click(
        Rect::new(
            title_rect.x + month_slide,
            title_rect.y,
            title_rect.w,
            title_rect.h,
        ),
        Action::CalendarMonth(-dash.month_offset),
    );
    ui.p.text(
        &title,
        Rect::new(
            title_rect.x + month_slide,
            title_rect.y,
            title_rect.w,
            title_rect.h,
        ),
        TextStyle::new(t.font.normal).weight(500.0).center(),
        pal.primary,
    );

    let first = state::first_weekday();
    let cell = area.w / 7.0;
    let mut y = area.y + header_h;
    // Weekday initials.
    for i in 0..7u32 {
        let wd = (first + i) % 7;
        // 2023-01-01 was a Sunday: day 1 + wd is that weekday.
        let name = format_date(2023, 1, 1 + wd, "ddd");
        let short = name;
        let weekday_font = t.font.smaller.min(
            (cell / (short.chars().count().max(1) as f32 * theme::CALENDAR_WEEKDAY_WIDTH))
                .max(t.font.small),
        );
        let c = if wd == 0 || wd == 6 {
            pal.secondary
        } else {
            pal.on_surface_variant
        };
        ui.p.text(
            &short,
            Rect::new(
                area.x + cell * i as f32 + month_slide,
                y,
                cell,
                cell * theme::CALENDAR_WEEKDAY_ROW_EM,
            ),
            TextStyle::new(weekday_font).weight(500.0).center(),
            c,
        );
    }
    y += cell * theme::CALENDAR_WEEKDAY_ROW_EM;
    let rows = (area.bottom() - y) / theme::CALENDAR_ROWS;
    for (i, day) in calendar::grid(year, month, first).iter().enumerate() {
        let col = (i % 7) as f32;
        let row = (i / 7) as f32;
        let cell_rect = Rect::new(
            area.x + col * cell + month_slide,
            y + row * rows,
            cell,
            rows,
        );
        let is_today = day.in_month && dash.month_offset == 0 && day.day == today.day;
        let mut colour = if day.in_month {
            pal.on_surface
        } else {
            pal.on_surface_variant
                .with_alpha(theme::CALENDAR_MUTED_ALPHA)
        };
        if is_today {
            let side = cell.min(rows) * theme::TODAY_MARKER_DIAMETER;
            let (cx, cy) = cell_rect.center();
            ui.p.circle(cx, cy, side / 2.0, pal.primary);
            colour = pal.on_primary;
        }
        let style =
            TextStyle::new(t.font.smaller)
                .center()
                .weight(if is_today { 600.0 } else { 400.0 });
        ui.p.text(&day.day.to_string(), cell_rect, style, colour);
    }
    ui.p.opacity = opacity;
    ui.p.unclip();
}

fn resources_card(ui: &mut Ui, rect: Rect, dash: &DashState) {
    let t = *ui.t;
    let pal = *ui.pal;
    ui.card(rect, t.rounding.extra_large);
    let usage = ui.state.usage;
    let s = text();
    let targets = [
        usage.cpu_available.then_some(usage.cpu.clamp(0.0, 1.0)),
        (usage.memory_total > 0).then_some(usage.memory().clamp(0.0, 1.0)),
        (usage.disk_total > 0).then_some(usage.disk().clamp(0.0, 1.0)),
    ];
    let values = dash.performance_values(targets, ui.now);
    let memory_warning = targets[1].is_some_and(|value| value >= theme::PERFORMANCE_MEMORY_WARNING);
    let storage_warning =
        targets[2].is_some_and(|value| value >= theme::PERFORMANCE_STORAGE_WARNING);
    let meters = [
        (
            icons::MEMORY,
            values[0],
            targets[0],
            s.cpu,
            String::new(),
            pal.primary,
        ),
        (
            icons::MEMORY_ALT,
            values[1],
            targets[1],
            s.memory,
            usage_pair(usage.memory_used, usage.memory_total),
            if memory_warning {
                pal.error
            } else {
                pal.secondary
            },
        ),
        (
            icons::HARD_DRIVE,
            values[2],
            targets[2],
            s.storage,
            usage_pair(usage.disk_used, usage.disk_total),
            if storage_warning {
                pal.error
            } else {
                pal.tertiary
            },
        ),
    ];
    let area = rect.inset(t.padding.large);
    let gap = t.spacing.medium;
    let column_w = (area.w - gap * 2.0).max(0.0) / 3.0;
    let card_pad = t.padding.medium;
    let percent_h = t.font.large * 1.45;
    let icon_h = t.icon.medium;
    let label_h = t.font.normal * 1.4;
    let detail_h = t.font.smaller * 2.5;
    let footer_h = icon_h + t.spacing.small + label_h + t.spacing.extra_small + detail_h;
    for (i, (glyph, value, target, label, detail, accent)) in meters.into_iter().enumerate() {
        let card = Rect::new(
            area.x + (column_w + gap) * i as f32,
            area.y,
            column_w,
            area.h,
        );
        ui.p.rect(card, t.rounding.large, pal.surface_container_high);
        let percent = target.map_or_else(|| "—".to_string(), |v| format!("{:.0}%", v * 100.0));
        ui.p.text(
            &percent,
            Rect::new(
                card.x + card_pad,
                card.y + card_pad,
                card.w - card_pad * 2.0,
                percent_h,
            ),
            TextStyle::new(t.font.large).weight(600.0).center(),
            accent,
        );

        let bar_w = (t.padding.large * theme::PERFORMANCE_BAR_WIDTH_EM).min(column_w * 0.18);
        let footer_y = card.bottom() - card_pad - footer_h;
        let track_top = card.y + card_pad + percent_h + t.spacing.small;
        let track_bottom = footer_y - t.spacing.medium;
        let track_h = (track_bottom - track_top).max(bar_w);
        let track = Rect::new(card.center().0 - bar_w / 2.0, track_top, bar_w, track_h);
        ui.p.rect(track, bar_w / 2.0, pal.on_surface.with_alpha(0.1));
        if let Some(value) = value {
            let min_fill = (bar_w * theme::PERFORMANCE_MIN_FILL_EM).min(track.h);
            let filled_h = (track.h * value.clamp(0.0, 1.0)).max(min_fill);
            ui.p.rect_vgradient(
                Rect::new(track.x, track.bottom() - filled_h, track.w, filled_h),
                bar_w / 2.0,
                accent.with_alpha(0.55),
                accent,
            );
        }

        let icon_y = footer_y + icon_h / 2.0;
        let cx = card.center().0;
        ui.p.icon(glyph, cx, icon_y, icon_h, 0.0, accent);
        ui.p.text(
            label,
            Rect::new(
                card.x + card_pad,
                icon_y + icon_h / 2.0 + t.spacing.small,
                card.w - card_pad * 2.0,
                label_h,
            ),
            TextStyle::new(t.font.normal).weight(500.0).center(),
            pal.on_surface,
        );
        if !detail.is_empty() {
            ui.p.text(
                &detail,
                Rect::new(
                    card.x + card_pad,
                    footer_y + footer_h - detail_h,
                    card.w - card_pad * 2.0,
                    detail_h,
                ),
                TextStyle::new(t.font.smaller).center().wrap(),
                pal.on_surface_variant,
            );
        }
    }
}

fn usage_pair(used: u64, total: u64) -> String {
    if total == 0 {
        "—".to_string()
    } else {
        format!("{} / {}", format_bytes(used), format_bytes(total))
    }
}

/// The playing song in the front style, as the music widget's: the cover
/// fills the card with the title over it, the progress and the controls;
/// the lyrics switch keeps its corner. A click on the cover brings the
/// player forward.
fn media_front(ui: &mut Ui, rect: Rect) {
    let t = *ui.t;
    let pal = *ui.pal;
    let radius = t.rounding.extra_large * 2.0;
    ui.card(rect, radius);
    let widget = norbanner_config::Widget {
        kind: "music".into(),
        style: "front".into(),
        ..Default::default()
    };
    super::widgets::music_front_at(ui, &widget, rect, rect.inset(t.padding.large), radius);
    // The lyrics switch, readable over any cover.
    let lyrics_on = ui.config.dashboard.lyrics;
    let switch = t.icon.medium + t.padding.small * 2.0;
    ui.icon_button(
        Rect::new(
            rect.right() - switch - t.padding.medium,
            rect.y + t.padding.medium,
            switch,
            switch,
        ),
        icons::MUSIC_NOTE,
        t.icon.medium,
        if lyrics_on { 1.0 } else { 0.0 },
        Some(if lyrics_on {
            pal.secondary_container
        } else {
            norbanner_theme::Color::rgba(0.0, 0.0, 0.0, 0.4)
        }),
        if lyrics_on {
            pal.on_secondary_container
        } else {
            norbanner_theme::Color::rgba(1.0, 1.0, 1.0, 0.92)
        },
        Action::ToggleLyrics,
    );
}

fn media_card(ui: &mut Ui, rect: Rect) {
    let t = *ui.t;
    let pal = *ui.pal;
    if ui.config.dashboard.media_style != "classic" {
        media_front(ui, rect);
        return;
    }
    let track = ui.state.media.clone();
    let radius = t.rounding.extra_large;
    ui.card(rect, radius);
    let inset = t.padding.large;
    let area = rect.inset(inset);
    let cover = (area.h * 0.68).min(area.w * 0.34).min(t.dash_cover * 1.35);
    let (cx, cy) = (area.x + cover / 2.0, area.y + area.h / 2.0);
    let cover_rect = Rect::new(cx - cover / 2.0, cy - cover / 2.0, cover, cover);
    let accent = ui.state.cover_color.unwrap_or(pal.primary);
    match track.as_ref().and_then(|t| t.artwork.clone()) {
        Some(art) => {
            ui.p.image(
                state::image_key(&format!(
                    "dashboard-cover:{}:{}",
                    track.as_ref().map_or("", |track| &track.title),
                    art.width
                )),
                &art,
                cover_rect,
                t.rounding.large,
            );
            ui.click(cover_rect, Action::OpenPlayer);
        }
        None => {
            ui.p.rect(cover_rect, t.rounding.large, accent.with_alpha(0.22));
            ui.p.icon(
                icons::MUSIC_NOTE,
                cx,
                cy,
                cover * 0.34,
                1.0,
                pal.on_surface_variant.with_alpha(0.68),
            );
        }
    }

    let x = cover_rect.right() + t.spacing.extra_large;
    let lyrics_on = ui.config.dashboard.lyrics;
    let switch = t.icon.medium + t.padding.small * 2.0;
    ui.icon_button(
        Rect::new(area.right() - switch, area.y, switch, switch),
        icons::MUSIC_NOTE,
        t.icon.medium,
        if lyrics_on { 1.0 } else { 0.0 },
        lyrics_on.then_some(pal.secondary_container),
        if lyrics_on {
            pal.on_secondary_container
        } else {
            pal.on_surface_variant
        },
        Action::ToggleLyrics,
    );
    let text_w = (area.right() - switch - t.spacing.medium - x).max(1.0);
    let controls_h = t.icon.large + t.padding.small * 2.0;
    let (title_y, title_h) = (area.y + area.h * 0.22, t.font.large * 1.5);
    let s = text();
    let (title, artist) = match &track {
        Some(track) => (
            track.title.clone(),
            if track.artist.is_empty() {
                s.unknown_artist.to_string()
            } else {
                track.artist.clone()
            },
        ),
        None => (s.nothing_playing.to_string(), String::new()),
    };
    let title_style = TextStyle::new(if track.is_some() {
        t.font.large
    } else {
        t.font.normal
    })
    .weight(600.0);
    let (title_width, _) = ui.p.measure(&title, title_style);
    let title_style = if title_width > text_w {
        TextStyle::new(t.font.normal).weight(600.0)
    } else {
        title_style
    };
    ui.p.text(
        &title,
        Rect::new(x, title_y, text_w, title_h),
        title_style,
        if track.is_some() {
            pal.on_surface
        } else {
            pal.on_surface_variant
        },
    );
    let artist_y = title_y + title_h;
    ui.p.text(
        &artist,
        Rect::new(x, artist_y, text_w, t.font.normal * 1.3),
        TextStyle::new(t.font.normal),
        pal.on_surface_variant,
    );

    // Elapsed and total time flank the progress track. Timeline is anchored
    // to the media event and only sampled when the shell redraws.
    let timeline = track.as_ref().and_then(|t| t.timeline);
    let (position, duration) = timeline.map_or((0.0, 0.0), |timeline| {
        (
            timeline.position_at(ui.now).as_secs_f32(),
            timeline.duration.as_secs_f32(),
        )
    });
    let time = |seconds: f32| {
        format!(
            "{:02}:{:02}",
            (seconds.max(0.0) as u64) / 60,
            (seconds.max(0.0) as u64) % 60
        )
    };
    if track.is_some() {
        let time_y = area.y + area.h * 0.57;
        let time_style = TextStyle::new(t.font.smaller);
        let elapsed = time(position);
        let total = time(duration);
        let time_w = t.font.smaller * 3.6;
        ui.p.text(
            &elapsed,
            Rect::new(x, time_y, time_w, t.font.normal),
            time_style,
            pal.on_surface_variant,
        );
        ui.p.text(
            &total,
            Rect::new(area.right() - time_w, time_y, time_w, t.font.normal),
            time_style.center(),
            pal.on_surface_variant,
        );
        let bar = Rect::new(
            x,
            time_y + t.font.normal + t.spacing.small,
            text_w.max(1.0),
            t.dash_progress * 0.45,
        );
        ui.p.rect(bar, bar.h / 2.0, pal.on_surface.with_alpha(0.16));
        if duration > 0.0 {
            let progress = (position / duration).clamp(0.0, 1.0);
            if progress > 0.0 {
                ui.p.rect(
                    Rect::new(bar.x, bar.y, (bar.w * progress).max(bar.h), bar.h),
                    bar.h / 2.0,
                    accent,
                );
            }
        }
    }

    // Previous, play/pause, next.
    let button = controls_h;
    let playing = track.as_ref().is_some_and(|t| t.playing);
    let row_w = button * 3.0 + t.spacing.small * 2.0;
    let mut bx = x + (text_w - row_w) / 2.0;
    let y = area.bottom() - controls_h;
    let controls = [
        (
            icons::SKIP_PREVIOUS,
            Control::Previous,
            track.as_ref().is_some_and(|t| t.previous),
        ),
        (
            if playing {
                icons::PAUSE
            } else {
                icons::PLAY_ARROW
            },
            Control::PlayPause,
            track.as_ref().is_some_and(|t| t.toggle),
        ),
        (
            icons::SKIP_NEXT,
            Control::Next,
            track.as_ref().is_some_and(|t| t.next),
        ),
    ];
    for (glyph, control, enabled) in controls {
        let b = Rect::new(bx, y, button, button);
        let is_play = control == Control::PlayPause;
        let (bg, fg) = if is_play && enabled {
            (Some(accent), pal.on_primary)
        } else {
            (None, pal.on_surface_variant)
        };
        if enabled {
            ui.icon_button(b, glyph, t.icon.large, 1.0, bg, fg, Action::Media(control));
        } else {
            let (bcx, bcy) = b.center();
            ui.p.icon(glyph, bcx, bcy, t.icon.large, 1.0, pal.outline);
        }
        bx += button + t.spacing.small;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_have_unique_stable_ids_and_renderers() {
        let ids = Page::ALL.map(|page| page.section().id);
        for (i, id) in ids.iter().enumerate() {
            assert!(!id.is_empty());
            assert!(!ids[..i].contains(id));
            let section = Page::ALL[i].section();
            assert!(!section.title.is_empty());
            assert_ne!(section.icon, '\0');
        }
    }

    #[test]
    fn category_selection_animates_the_page_change() {
        let now = Instant::now();
        let mut dash = DashState::default();

        dash.select(Page::Media, now);

        assert_eq!(dash.page, Page::Media);
        assert!(dash.animating(now));
        assert!(!dash.animating(now + std::time::Duration::from_millis(300)));
    }

    #[test]
    fn calendar_month_changes_slide_and_finish() {
        let now = Instant::now();
        let dash = DashState {
            month_offset: 1,
            ..DashState::default()
        };

        assert!(dash.animating(now));
        let (progress, direction) = dash.calendar_transition(now);
        assert_eq!(direction, 1.0);
        assert!(progress < 1.0);

        let later = now + Duration::from_millis(300);
        let (progress, _) = dash.calendar_transition(later);
        assert_eq!(progress, 1.0);
        assert!(!dash.animating(later));
    }
}
