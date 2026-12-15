//! The drawer at the top of the screen: who is signed in and for how long,
//! a large clock, the month, resource meters, the weather and what is
//! playing, all in one view.
//!
//! ```text
//! ┌────────────────────────────┬───────────┬─────────┐
//! │ user · uptime              │  weather  │         │
//! ├────────┬───────────────────┼───────────┤  media  │
//! │ clock  │    calendar       │ resources │         │
//! └──────────────────────────────────────────────────┘
//! ```

<<<<<<< HEAD
use std::{
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};
=======
use std::time::Instant;
>>>>>>> v0.1.88

use crate::{
    actions::Action,
    icons,
    render::paint::TextStyle,
    state::{self, format_date},
    strings::{text, word},
    ui::{Ctx, Slider, Ui},
};
use norbanner_core::{calendar, geom::Rect};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Dashboard,
    /// The full forecast, opened from the summary or the bar's weather item.
    Weather,
<<<<<<< HEAD
    Workspaces,
    Terminal,
}

impl Page {
    pub const ALL: [Self; 6] = [
        Self::Dashboard,
        Self::Media,
        Self::Performance,
        Self::Weather,
        Self::Workspaces,
        Self::Terminal,
    ];

    fn index(self) -> usize {
        match self {
            Self::Dashboard => 0,
            Self::Media => 1,
            Self::Performance => 2,
            Self::Weather => 3,
            Self::Workspaces => 4,
            Self::Terminal => 5,
        }
    }

    fn section(self) -> Section {
        match self {
            Self::Dashboard => Section {
                id: "dashboard",
                title: "tab_dashboard",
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
            Self::Terminal => Section {
                id: "terminal",
                title: "tab_terminal",
                icon: icons::TERMINAL,
                draw: |ui, area, _| terminal_page(ui, area),
            },
=======
}

impl Page {
    fn index(self) -> usize {
        match self {
            Self::Dashboard => 0,
            Self::Weather => 1,
>>>>>>> v0.1.88
        }
    }
}

/// A dashboard section's stable identity, localized title, optional icon,
/// and body renderer. Kept separate from Settings persistence so existing
/// configurations and tab navigation remain unchanged in this part.
struct Section {
    id: &'static str,
    title: &'static str,
    icon: char,
    draw: fn(&mut Ui, Rect, &DashState),
}

/// Shared dashboard geometry and motion. Values are logical pixels before
/// the dashboard density scale is applied.
mod theme {
    pub const TAB_INSET: f32 = 3.0;
    pub const TAB_WIDTH_EM: f32 = 8.4;
    pub const TAB_HEIGHT_EM: f32 = 2.45;
    pub const TAB_TRACK_ALPHA: f32 = 0.48;
    pub const TAB_ACTIVE_ALPHA: f32 = 0.58;
    pub const WORKSPACE_ACTIVE_ALPHA: f32 = 0.34;
    pub const TILE_ALPHA: f32 = 0.42;
    pub const PERFORMANCE_RING_TRACK_ALPHA: f32 = 0.24;
    pub const PERFORMANCE_RING_SWEEP: f32 = 4.72;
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
    pub const PERFORMANCE_MEMORY_WARNING: f32 = 0.85;
    pub const PERFORMANCE_STORAGE_WARNING: f32 = 0.9;
    pub const WINDOW_WIDTH: [f32; 6] = [1.0, 0.92, 0.90, 0.90, 0.94, 0.94];
    pub const WINDOW_HEIGHT: [f32; 6] = [1.0, 0.96, 0.95, 0.98, 0.96, 0.94];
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
    weather_w: f32,
}

fn layout(ui: &Ctx) -> Layout {
    let t = ui.t;
<<<<<<< HEAD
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
        t.dash_media_width * 1.3
=======
    let cell = t.font.normal * 2.0;
    // The cover style wants room: the song takes more width and the
    // meters slim down to make it.
    let front = ui.config.dashboard.media_style != "classic";
    let (meter, media) = if front {
        (t.font.small * 2.2, t.dash_media_width * 1.3)
>>>>>>> v0.1.88
    } else {
        t.dash_media_width
    };
    Layout {
<<<<<<< HEAD
        user_h: theme::PROFILE_AVATAR_HEIGHT + t.padding.large * 2.0,
        row_h: cell * 7.0 + t.font.large * 2.0 + t.padding.large * 2.0,
        date_w,
=======
        user_h: 56.0 + t.padding.large * 2.0,
        row_h: cell * 7.0 + t.font.large * 1.6 + t.padding.large * 2.0,
        date_w: t.dash_date_width * 0.95,
>>>>>>> v0.1.88
        calendar_w: cell * 7.0 + t.padding.large * 2.0,
        resources_w: t.font.normal * 11.0 + t.padding.large * 2.0,
        media_w: media,
        weather_w: t.dash_media_width * 0.95,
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
    let area = rect.inset(t.padding.large);
<<<<<<< HEAD
    let pages = visible_pages(ui.config);
    let active = if pages.contains(&dash.page) {
        dash.page
    } else {
        pages.first().copied().unwrap_or(Page::Dashboard)
    };
    let tabs_w = tabs_width_for(&t, pages.len().max(1), area.w);
    tabs(
        ui,
        (area.x + (area.w - tabs_w) / 2.0, area.y),
        area.w,
        dash,
        &pages,
        active,
    );
    let head = tabs_height(&t);
    let body = Rect::new(area.x, area.y + head + gap, area.w, area.h - head - gap);
=======
>>>>>>> v0.1.88
    let (progress, direction) = dash.transition(ui.now);
    let before = ui.p.opacity;
    ui.p.opacity *= progress;
    let body = Rect::new(
<<<<<<< HEAD
        body.x + direction * (1.0 - progress) * t.spacing.large_increased,
        body.y,
        body.w,
        body.h,
    );
    (active.section().draw)(ui, body, dash);
    ui.p.opacity = before;
}

/// Height of the tab switch.
fn tabs_height(t: &crate::tokens::Tokens) -> f32 {
    t.font.normal * theme::TAB_HEIGHT_EM
}

/// Width of one tab of the switch.
fn tab_width(t: &crate::tokens::Tokens, available_w: f32, count: usize) -> f32 {
    let preferred = t.font.normal * theme::TAB_WIDTH_EM;
    let per_tab = ((available_w - theme::TAB_INSET * 2.0) / count.max(1) as f32).max(t.icon.small);
    preferred.min(per_tab)
}

fn tabs_width_for(t: &crate::tokens::Tokens, count: usize, available_w: f32) -> f32 {
    tab_width(t, available_w, count) * count as f32 + theme::TAB_INSET * 2.0
}

fn visible_pages(config: &norbanner_config::Config) -> Vec<Page> {
    let pages = Page::ALL
        .into_iter()
        .filter(|page| {
            config
                .dashboard
                .sections
                .iter()
                .any(|id| id == page.section().id)
        })
        .collect::<Vec<_>>();
    if pages.is_empty() {
        vec![Page::Dashboard]
    } else {
        pages
    }
}

/// The category switch: the open page is filled and the rest are a click away.
fn tabs(
    ui: &mut Ui,
    at: (f32, f32),
    available_w: f32,
    dash: &DashState,
    pages: &[Page],
    active: Page,
) {
    let t = *ui.t;
    let pal = *ui.pal;
    let tab_w = tab_width(&t, available_w, pages.len().max(1));
    let track = Rect::new(
        at.0,
        at.1,
        tabs_width_for(&t, pages.len().max(1), available_w),
        tabs_height(&t),
    );
    ui.p.rect(
        track,
        track.h / 2.0,
        pal.surface_container_high
            .with_alpha(theme::TAB_TRACK_ALPHA),
    );
    let selected = pages.iter().position(|page| *page == active).unwrap_or(0);
    let pill_index = dash
        .previous_page
        .and_then(|previous| pages.iter().position(|page| *page == previous))
        .map_or(selected as f32, |from| {
            let (progress, _) = dash.transition(ui.now);
            from as f32 + (selected as f32 - from as f32) * progress
        });
    let pill = Rect::new(
        track.x + theme::TAB_INSET + tab_w * pill_index,
        track.y + theme::TAB_INSET,
        tab_w,
        track.h - theme::TAB_INSET * 2.0,
    );
    ui.p.rect(
        pill,
        pill.h / 2.0,
        pal.primary_container.with_alpha(theme::TAB_ACTIVE_ALPHA),
    );
    for (i, page) in pages.iter().copied().enumerate() {
        let pill = Rect::new(
            track.x + theme::TAB_INSET + tab_w * i as f32,
            track.y + theme::TAB_INSET,
            tab_w,
            track.h - theme::TAB_INSET * 2.0,
        );
        let section = page.section();
        let open = page == active;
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
        let label = word(section.title);
        let mut style = TextStyle::new(t.font.normal * 0.92).weight(600.0);
        let icon_w = t.icon.small;
        let gap = t.spacing.small;
        let text_room = (pill.w - t.padding.small * 2.0 - icon_w - gap).max(1.0);
        let (measured_w, _) = ui.p.measure(label, style);
        if measured_w > text_room {
            style.size *= (text_room / measured_w).clamp(0.72, 1.0);
        }
        let (label_w, _) = ui.p.measure(label, style);
        let group_w = icon_w + gap + label_w.min(text_room);
        let left = pill.center().0 - group_w / 2.0;
        let ink = if open {
            pal.primary
        } else {
            pal.on_surface_variant
        };
        ui.p.icon(
            section.icon,
            left + icon_w / 2.0,
            pill.center().1,
            icon_w,
            0.0,
            ink,
        );
        ui.p.text(
            label,
            Rect::new(
                left + icon_w + gap,
                pill.y,
                (group_w - icon_w - gap).max(1.0),
                pill.h,
            ),
            style,
            ink,
        );
    }
}

/// The weather category: a refresh button over the weather page.
fn weather_tab(ui: &mut Ui, area: Rect) {
=======
        area.x + direction * (1.0 - progress) * 18.0,
        area.y,
        area.w,
        area.h,
    );
    match dash.page {
        Page::Dashboard => dashboard_page(ui, body, dash),
        Page::Weather => weather_page(ui, body),
    }
    ui.p.opacity = before;
}

/// The full weather page, a click away from the summary and the bar's
/// weather item: a back button and a refresh button over the forecast.
fn weather_page(ui: &mut Ui, area: Rect) {
>>>>>>> v0.1.88
    let t = *ui.t;
    let pal = *ui.pal;
    let gap = t.spacing.medium;
    let head = t.font.normal * 2.6;
    ui.icon_button(
        Rect::new(area.x, area.y, head, head),
        icons::CHEVRON_LEFT,
        t.icon.medium,
        0.0,
        Some(pal.surface_container_high),
        pal.on_surface_variant,
        Action::DashboardPage(Page::Dashboard),
    );
    ui.icon_button(
        Rect::new(area.right() - head, area.y, head, head),
        icons::CACHED,
        t.icon.medium,
        0.0,
        Some(
            pal.surface_container_high
                .with_alpha(theme::TAB_TRACK_ALPHA),
        ),
        pal.on_surface_variant,
        Action::RefreshWeather,
    );
    ui.p.text(
        word("tab_weather"),
        Rect::new(
            area.x + head + gap,
            area.y,
            area.w - head * 2.0 - gap * 2.0,
            head,
        ),
        TextStyle::new(t.font.large).weight(600.0),
        pal.on_surface,
    );
    let body = Rect::new(area.x, area.y + head + gap, area.w, area.h - head - gap);
    super::weather::page(ui, body);
}

fn terminal_page(ui: &mut Ui, area: Rect) {
    let t = *ui.t;
    let pal = *ui.pal;
    ui.card(area, t.rounding.extra_large);
    let inner = area.inset(t.padding.large);
    ui.p.rect(
        inner,
        t.rounding.large,
        pal.surface_container_high.with_alpha(theme::TILE_ALPHA),
    );
    let icon = (t.icon.large * 1.5).min(inner.h * 0.2).max(t.icon.large);
    let (cx, cy) = (inner.center().0, inner.y + inner.h * 0.34);
    ui.p.icon(icons::TERMINAL, cx, cy, icon, 0.0, pal.primary);
    ui.p.text(
        word("tab_terminal"),
        Rect::new(inner.x, cy + icon, inner.w, t.font.large * 1.8),
        TextStyle::new(t.font.large).weight(700.0).center(),
        pal.on_surface,
    );
    ui.p.text(
        word("terminal_hint"),
        Rect::new(
            inner.x + t.padding.large,
            cy + icon + t.font.large * 2.0,
            inner.w - t.padding.large * 2.0,
            t.font.normal * 2.8,
        ),
        TextStyle::new(t.font.normal).center().wrap(),
        pal.on_surface_variant,
    );
    let button_w = (t.font.normal * 18.0).min((inner.w - t.padding.large * 2.0).max(1.0));
    let button_h = (t.font.normal * 2.8).min(inner.h * 0.13);
    let button = Rect::new(
        cx - button_w / 2.0,
        inner.bottom() - button_h - t.padding.large,
        button_w,
        button_h,
    );
    ui.p.rect(button, button.h / 2.0, pal.primary);
    ui.button(
        button,
        button.h / 2.0,
        pal.on_primary,
        Action::Launch("wt.exe".into()),
    );
    ui.p.text(
        word("terminal_open"),
        button,
        TextStyle::new(t.font.normal).weight(650.0).center(),
        pal.on_primary,
    );
}

fn dashboard_page(ui: &mut Ui, area: Rect, dash: &DashState) {
    let t = *ui.t;
    let l = layout(&ui.ctx());
    let gap = t.spacing.medium;
<<<<<<< HEAD
    let media_x = area.right() - l.media_w;
    let main_w = media_x - gap - area.x;
    // The reference puts a small weather summary beside the profile instead
    // of stretching one profile card across the whole dashboard.
    let weather_w = (main_w * 0.27).clamp(l.date_w * 1.15, main_w * 0.35);
    let weather = Rect::new(area.x, area.y, weather_w, l.user_h);
    let user_x = weather.right() + gap;
    let user = Rect::new(user_x, area.y, (media_x - gap - user_x).max(1.0), l.user_h);
    let row_y = area.y + l.user_h + gap;
    let row_h = area.bottom() - row_y;
    let date = Rect::new(area.x, row_y, l.date_w, row_h);
    let calendar_x = date.right() + gap;
    let calendar = Rect::new(calendar_x, row_y, l.calendar_w, row_h);
    let resources_x = calendar.right() + gap;
    let resources = Rect::new(resources_x, row_y, media_x - gap - resources_x, row_h);
    let media = Rect::new(media_x, area.y, l.media_w, area.h);
    dashboard_weather(ui, weather);
=======
    let left_w = l.date_w + l.calendar_w + l.resources_w + gap * 2.0;
    let weather_w = l.weather_w.min(left_w - gap);
    let user = Rect::new(area.x, area.y, left_w - gap - weather_w, l.user_h);
    let weather = Rect::new(area.x + left_w - weather_w, area.y, weather_w, l.user_h);
    let row_y = area.y + l.user_h + gap;
    let date = Rect::new(area.x, row_y, l.date_w, l.row_h);
    let calendar = Rect::new(date.right() + gap, row_y, l.calendar_w, l.row_h);
    let resources = Rect::new(calendar.right() + gap, row_y, l.resources_w, l.row_h);
    let media = Rect::new(
        area.x + left_w + gap,
        area.y,
        l.media_w,
        l.user_h + gap + l.row_h,
    );
>>>>>>> v0.1.88
    user_card(ui, user);
    super::weather::summary(ui, weather);
    date_card(ui, date);
    calendar_card(ui, calendar, dash);
<<<<<<< HEAD
    short_resources(ui, resources, dash);
    dashboard_media(ui, media);
}

fn dashboard_weather(ui: &mut Ui, rect: Rect) {
    let t = *ui.t;
    let pal = *ui.pal;
    ui.card(rect, t.rounding.extra_large);
    let inner = rect.inset(t.padding.small);
    let condition_h = t.font.smaller * 1.5;
    let weather_chip = Rect::new(inner.x, inner.y, inner.w, (inner.h - condition_h).max(1.0));
    super::weather::chip(ui, weather_chip, false);
    if let Some(report) = ui.state.weather.report.as_ref() {
        let condition = word(crate::weather::label_key(crate::weather::kind(report.code)));
        ui.p.text(
            condition,
            Rect::new(
                inner.x + t.padding.large,
                inner.bottom() - condition_h,
                (inner.w - t.padding.large * 2.0).max(1.0),
                t.font.smaller * 1.4,
            ),
            TextStyle::new(t.font.smaller).center(),
            pal.on_surface_variant,
        );
    } else {
        let status = if ui.state.weather.loading {
            word("weather_loading")
        } else if ui.state.weather.error.is_some() {
            word("weather_retry")
        } else {
            word("weather_loading")
        };
        ui.p.text(
            status,
            Rect::new(
                inner.x + t.padding.small,
                inner.bottom() - condition_h,
                (inner.w - t.padding.small * 2.0).max(1.0),
                t.font.smaller * 1.4,
            ),
            TextStyle::new(t.font.smaller * 0.9).center(),
            pal.on_surface_variant,
        );
    }
}

fn media_page(ui: &mut Ui, area: Rect) {
    let t = *ui.t;
    let pal = *ui.pal;
    ui.card(area, t.rounding.extra_large * 1.35);

    let inner = area.inset(t.padding.large);
    let gap = t.spacing.extra_large;
    let cover_w = inner.w * 0.27;
    let lyrics_w = inner.w * 0.27;
    let details_w = (inner.w - cover_w - lyrics_w - gap * 2.0).max(1.0);
    let cover_area = Rect::new(inner.x, inner.y, cover_w, inner.h);
    let details = Rect::new(cover_area.right() + gap, inner.y, details_w, inner.h);
    let lyrics = Rect::new(details.right() + gap, inner.y, lyrics_w, inner.h);
    let track = ui.state.media.as_ref();
    let accent = ui.state.cover_color.unwrap_or(pal.primary);

    // Cover visualiser: artwork stays the visual anchor while the outer
    // sound-reactive ticks frame the cover without duplicating the seek line.
    let (cx, cy) = cover_area.center();
    let cover_side = (cover_area.w * 0.72).min(cover_area.h * 0.72).max(1.0);
    let cover_rect = Rect::new(
        cx - cover_side * 0.5,
        cy - cover_side * 0.5,
        cover_side,
        cover_side,
    );
    let bands = &ui.state.spectrum.bands;
    for i in 0..40 {
        let angle = std::f32::consts::TAU * i as f32 / 40.0 - std::f32::consts::FRAC_PI_2;
        let band = if bands.is_empty() {
            0.0
        } else {
            bands[i * bands.len() / 40].clamp(0.0, 1.0)
        };
        let level = if track.is_some_and(|track| track.playing) {
            band
        } else {
            0.0
        };
        let from = cover_side * 0.54;
        let to = from + t.spacing.extra_small + level * t.padding.small;
        ui.p.line(
            (cx + angle.cos() * from, cy + angle.sin() * from),
            (cx + angle.cos() * to, cy + angle.sin() * to),
            (cover_side * 0.009).max(1.0),
            accent.with_alpha(if level > 0.03 { 0.9 } else { 0.32 }),
        );
    }
    if let Some(art) = track.and_then(|track| track.artwork.as_ref()) {
        ui.p.image(
            state::image_key(&format!(
                "media-cover:{}:{}",
                track.map_or("", |track| track.title.as_str()),
                art.width
            )),
            art,
            cover_rect,
            cover_side * 0.5,
        );
        ui.click(cover_rect, Action::OpenPlayer);
    } else {
        ui.p.circle(cx, cy, cover_side * 0.5, accent.with_alpha(0.18));
        ui.p.icon(
            icons::MUSIC_NOTE,
            cx,
            cy,
            cover_side * 0.3,
            1.0,
            pal.on_surface_variant.with_alpha(0.72),
        );
    }

    // Track information and seek line use one clear column, without a
    // nested card competing with the album art.
    let content = details;
    let title = track.map_or(text().nothing_playing, |track| track.title.as_str());
    let artist = track.map_or("", |track| {
        if track.artist.is_empty() {
            text().unknown_artist
        } else {
            track.artist.as_str()
        }
    });
    let title_size = t.font.large * 1.18;
    let title_y = content.y + content.h * 0.17;
    ui.p.text(
        title,
        Rect::new(content.x, title_y, content.w, title_size * 1.65),
        TextStyle::new(title_size).weight(700.0),
        pal.on_surface,
    );
    let metadata_y = title_y + title_size * 1.75;
    ui.p.text(
        artist,
        Rect::new(content.x, metadata_y, content.w, t.font.normal * 1.5),
        TextStyle::new(t.font.normal).weight(550.0),
        pal.on_surface,
    );
    if let Some(track) = track {
        let album = if track.album.is_empty() {
            text().unknown_album
        } else {
            track.album.as_str()
        };
        ui.p.text(
            album,
            Rect::new(
                content.x,
                metadata_y + t.font.normal * 1.55,
                content.w,
                t.font.smaller * 1.45,
            ),
            TextStyle::new(t.font.smaller),
            pal.on_surface_variant,
        );
    }

    let timeline = track.and_then(|track| track.timeline);
    let (position, duration) = timeline.map_or((0.0, 0.0), |timeline| {
        (
            timeline.position_at(ui.now).as_secs_f32(),
            timeline.duration.as_secs_f32(),
        )
    });
    let elapsed = format!(
        "{}:{:02}",
        position.max(0.0) as u64 / 60,
        position.max(0.0) as u64 % 60
    );
    let total = format!(
        "{}:{:02}",
        duration.max(0.0) as u64 / 60,
        duration.max(0.0) as u64 % 60
    );
    let time_y = content.y + content.h * 0.60;
    ui.p.text(
        &elapsed,
        Rect::new(
            content.x,
            time_y,
            t.font.smaller * 4.0,
            t.font.normal * 1.35,
        ),
        TextStyle::new(t.font.smaller),
        pal.on_surface_variant,
    );
    let total_style = TextStyle::new(t.font.smaller);
    let total_width = ui.p.measure(&total, total_style).0;
    ui.p.text(
        &total,
        Rect::new(
            content.right() - total_width,
            time_y,
            total_width,
            t.font.normal * 1.35,
        ),
        total_style,
        pal.on_surface_variant,
    );

    let wave = Rect::new(
        content.x,
        time_y + t.font.normal * 1.55,
        content.w,
        (t.dash_progress * 0.8).max(4.0),
    );
    let progress = if duration > 0.0 {
        (position / duration).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let samples = 64;
    let wave_y = wave.y + wave.h * 0.5;
    let points: Vec<(f32, f32)> = (0..=samples)
        .map(|i| {
            let u = i as f32 / samples as f32;
            let shape = (u * std::f32::consts::TAU * 3.0).sin() * 0.34
                + (u * std::f32::consts::TAU * 6.0).sin() * 0.12;
            (wave.x + wave.w * u, wave_y - shape * wave.h)
        })
        .collect();
    for pair in points.windows(2) {
        let mid = (pair[0].0 + pair[1].0) * 0.5;
        let active = duration > 0.0 && (mid - wave.x) / wave.w <= progress;
        ui.p.line(
            pair[0],
            pair[1],
            wave.h.max(2.0) * 0.32,
            if active {
                accent
            } else {
                pal.on_surface_variant.with_alpha(0.42)
            },
        );
    }
    if track.is_some_and(|track| track.can_seek) && duration > 0.0 {
        ui.hslider(
            Rect::new(
                wave.x,
                wave.y - t.padding.small,
                wave.w,
                wave.h + t.padding.small * 2.0,
            ),
            Slider::MediaSeek,
        );
    }

    let controls_h = (t.icon.large + t.padding.small).min(content.h * 0.12);
    super::widgets::media_transport(
        ui,
        Rect::new(
            content.x + content.w * 0.08,
            content.bottom() - controls_h,
            content.w * 0.84,
            controls_h,
        ),
        accent,
    );

    // Lyrics heading and its quiet empty state occupy their own aligned
    // column; the source chip mirrors Caelestia's player selector at foot.
    let heading_y = lyrics.y + t.spacing.medium;
    let heading_icon = Rect::new(lyrics.x, heading_y, t.icon.small, t.icon.small);
    draw_lyrics_icon(ui, heading_icon, pal.on_surface);
    ui.p.text(
        text().lyrics,
        Rect::new(
            heading_icon.right() + t.spacing.small,
            heading_y - t.font.smaller * 0.12,
            lyrics.w - t.icon.small - t.spacing.small * 2.0 - t.icon.small,
            t.font.normal * 1.5,
        ),
        TextStyle::new(t.font.normal).weight(650.0),
        pal.on_surface,
    );
    let menu = Rect::new(
        lyrics.right() - t.icon.small,
        heading_y,
        t.icon.small,
        t.icon.small,
    );
    ui.click(menu, Action::ToggleLyrics);
    let (mx, my) = menu.center();
    for offset in [-3.0, 0.0, 3.0] {
        ui.p.circle(mx, my + offset, 1.15, pal.on_surface_variant);
    }

    let lyric_inner = Rect::new(
        lyrics.x,
        heading_y + t.icon.small + t.spacing.small,
        lyrics.w,
        (lyrics.bottom() - heading_y - t.icon.small - t.spacing.small * 2.0).max(1.0),
    );
    if let Some(view) = ui.state.lyrics.as_ref() {
        let current = view.current.and_then(|i| view.lines.get(i));
        let previous = view.previous.and_then(|i| view.lines.get(i));
        let line_h = t.font.normal * 2.0;
        let center_y = lyric_inner.y + lyric_inner.h * 0.42;
        if let Some(previous) = previous.filter(|line| !line.text.is_empty()) {
            ui.p.text(
                &previous.text,
                Rect::new(
                    lyric_inner.x,
                    center_y - line_h * 1.15,
                    lyric_inner.w,
                    line_h,
                ),
                TextStyle::new(t.font.smaller).center(),
                pal.on_surface_variant.with_alpha(0.62),
            );
        }
        if let Some(current) = current.filter(|line| !line.text.is_empty()) {
            ui.p.text(
                &current.text,
                Rect::new(lyric_inner.x, center_y, lyric_inner.w, line_h * 1.6),
                TextStyle::new(t.font.normal * 1.08)
                    .weight(650.0)
                    .center()
                    .wrap(),
                accent,
            );
            if let Some(next) = view
                .current
                .and_then(|i| view.lines.get(i + 1))
                .filter(|line| !line.text.is_empty())
            {
                ui.p.text(
                    &next.text,
                    Rect::new(
                        lyric_inner.x,
                        center_y + line_h * 1.7,
                        lyric_inner.w,
                        line_h,
                    ),
                    TextStyle::new(t.font.smaller).center(),
                    pal.on_surface_variant.with_alpha(0.72),
                );
            }
        } else {
            draw_no_lyrics(
                ui,
                lyric_inner,
                pal.on_surface_variant,
                t.font.normal,
                t.spacing.medium,
            );
        }
    } else {
        draw_no_lyrics(
            ui,
            lyric_inner,
            pal.on_surface_variant,
            t.font.normal,
            t.spacing.medium,
        );
    }

    if let Some(source) = track
        .map(|track| player_source_label(&track.app))
        .filter(|s| !s.is_empty())
    {
        let chip_w = (lyrics.w * 0.82).min(lyrics.w);
        let chip_h = t.font.smaller * 2.2;
        let chip = Rect::new(
            lyrics.center().0 - chip_w / 2.0,
            lyrics.bottom() - chip_h - t.spacing.small,
            chip_w,
            chip_h,
        );
        ui.p.rect(chip, chip.h / 2.0, accent.with_alpha(0.12));
        ui.click(chip, Action::OpenPlayer);
        let (chip_x, chip_y) = chip.center();
        ui.p.icon(
            icons::OPEN_IN_NEW,
            chip_x - chip.w * 0.35,
            chip_y,
            t.icon.small * 0.62,
            1.0,
            accent,
        );
        ui.p.text(
            &source,
            Rect::new(chip_x - chip.w * 0.24, chip.y, chip.w * 0.68, chip.h),
            TextStyle::new(t.font.smaller * 0.82).center(),
            pal.on_surface_variant,
        );
    }
}

fn draw_no_lyrics(
    ui: &mut Ui,
    area: Rect,
    muted: norbanner_theme::Color,
    font_size: f32,
    spacing: f32,
) {
    let (cx, cy) = (area.center().0, area.y + area.h * 0.40);
    let radius = font_size * 0.95;
    ui.p.arc(
        cx,
        cy,
        radius,
        0.0,
        std::f32::consts::TAU,
        2.0,
        muted.with_alpha(0.72),
    );
    ui.p.circle(cx - radius * 0.32, cy - radius * 0.15, 1.8, muted);
    ui.p.circle(cx + radius * 0.32, cy - radius * 0.15, 1.8, muted);
    ui.p.line(
        (cx - radius * 0.34, cy + radius * 0.42),
        (cx, cy + radius * 0.18),
        2.0,
        muted,
    );
    ui.p.line(
        (cx, cy + radius * 0.18),
        (cx + radius * 0.34, cy + radius * 0.42),
        2.0,
        muted,
    );
    ui.p.text(
        text().no_lyrics,
        Rect::new(area.x, cy + radius + spacing, area.w, font_size * 1.7),
        TextStyle::new(font_size * 0.9).center(),
        muted.with_alpha(0.9),
    );
}

fn draw_lyrics_icon(ui: &mut Ui, area: Rect, colour: norbanner_theme::Color) {
    let w = area.w * 0.56;
    let h = area.h * 0.68;
    let x = area.x + area.w * 0.13;
    let y = area.y + (area.h - h) * 0.5;
    let weight = (area.w * 0.075).max(1.0);
    ui.p.line((x, y), (x + w * 0.72, y), weight, colour);
    ui.p.line((x, y), (x, y + h), weight, colour);
    ui.p.line((x, y + h), (x + w * 0.72, y + h), weight, colour);
    ui.p.line(
        (x + w * 0.72, y),
        (x + w * 0.72, y + h * 0.58),
        weight,
        colour,
    );
    for row in 0..3 {
        let line_y = y + h * (0.28 + row as f32 * 0.23);
        ui.p.line(
            (x + w * 0.16, line_y),
            (x + w * 0.58, line_y),
            weight,
            colour,
        );
    }
    ui.p.line(
        (x + w * 0.58, y + h * 0.94),
        (x + w * 0.95, y + h * 0.57),
        weight * 1.4,
        colour,
    );
}

fn player_source_label(app: &str) -> String {
    let leaf = app.rsplit(['!', '\\', '/']).next().unwrap_or(app);
    let leaf = leaf
        .strip_suffix(".exe")
        .or_else(|| leaf.strip_suffix(".EXE"))
        .unwrap_or(leaf);
    match leaf.to_ascii_lowercase().as_str() {
        "firefox" | "mozilla firefox" => "Mozilla Firefox".to_string(),
        "chrome" | "google chrome" => "Google Chrome".to_string(),
        "msedge" | "microsoft edge" | "edge" => "Microsoft Edge".to_string(),
        "spotify" => "Spotify".to_string(),
        "vlc" => "VLC".to_string(),
        _ => leaf.replace(['.', '_'], " "),
    }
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
        ui.p.rect(
            row,
            t.rounding.medium,
            pal.surface_container_high.with_alpha(theme::TILE_ALPHA),
        );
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
        format!(
            "{:.1} / {:.1} GiB",
            used as f64 / 1_073_741_824.0,
            total as f64 / 1_073_741_824.0
        )
    }
}

/// The dashboard music column follows Caelestia's cover, metadata, transport,
/// and small animated mascot composition while retaining Norbanner's seek bar.
fn dashboard_media(ui: &mut Ui, rect: Rect) {
    let t = *ui.t;
    let pal = *ui.pal;
    let radius = t.rounding.extra_large * 1.5;
    ui.card(rect, radius);
    let area = rect.inset(t.padding.large);
    let track = ui.state.media.as_ref();
    let accent = ui.state.cover_color.unwrap_or(pal.primary);
    let cover = (area.w - t.padding.large * 2.0)
        .min(area.h * 0.34)
        .min(t.dash_cover * 1.15)
        .max(1.0);
    let cx = area.center().0;
    let cover_y = area.y + t.padding.medium + cover / 2.0;
    let ring_w = (t.padding.small * 0.35).max(1.5);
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
    // Caelestia's cover visualiser uses sound-reactive marks around the
    // artwork. Norbanner's WASAPI spectrum supplies the height of each.
    for (i, band) in ui.state.spectrum.bands.iter().enumerate() {
        let angle = std::f32::consts::TAU * i as f32 / ui.state.spectrum.bands.len() as f32
            - std::f32::consts::FRAC_PI_2;
        let level = if track.is_some_and(|track| track.playing) {
            *band
        } else {
            0.0
        };
        let inner = ring_r + ring_w * 0.8;
        let outer = inner + t.spacing.extra_small + level * t.padding.medium;
        ui.p.line(
            (cx + angle.cos() * inner, cover_y + angle.sin() * inner),
            (cx + angle.cos() * outer, cover_y + angle.sin() * outer),
            (ring_w * 0.55).max(1.0),
            accent.with_alpha(if level > 0.03 {
                0.45 + level * 0.55
            } else {
                0.28
            }),
        );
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

    let text_w = (area.w - t.padding.small * 2.0).max(1.0);
    let title_y = cover_rect.bottom() + t.spacing.medium;
    let title_h = t.font.normal * 1.45;
    let metadata_h = t.font.smaller * 1.25;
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
    let album = track.map_or_else(String::new, |track| {
        if track.album.is_empty() {
            text().unknown_album.to_string()
        } else {
            track.album.clone()
        }
    });
    if track.is_some() {
        ui.p.text(
            &album,
            Rect::new(area.x + t.padding.small, progress_y, text_w, metadata_h),
            TextStyle::new(t.font.smaller).center(),
            pal.on_surface_variant,
        );
        progress_y += metadata_h;
    }
    if !artist.is_empty() {
        ui.p.text(
            &artist,
            Rect::new(area.x + t.padding.small, progress_y, text_w, metadata_h),
            TextStyle::new(t.font.smaller).center(),
            pal.on_surface_variant,
        );
        progress_y += metadata_h;
    }
    let mut content_bottom = progress_y;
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
        content_bottom = bar.bottom() + t.spacing.extra_small;
        ui.p.rect(bar, bar.h / 2.0, pal.on_surface.with_alpha(0.14));
        if track.is_some_and(|track| track.can_seek) && duration > 0.0 {
            ui.hslider(
                Rect::new(
                    bar.x,
                    bar.y - t.padding.small,
                    bar.w,
                    bar.h + t.padding.small * 2.0,
                ),
                Slider::MediaSeek,
            );
        }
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

    let button = (t.icon.medium + t.padding.small * 1.6).min(area.w * 0.22);
    let cat = dashboard_cat_frame(ui.now, &ui.state.dashboard_mascot);
    let cat_height = cat.map_or(0.0, |_| {
        let spare = (area.bottom() - content_bottom - button - t.spacing.small * 2.0).max(0.0);
        (area.w * 0.42).min(spare * 0.84)
    });
    let controls = Rect::new(
        area.x + t.padding.small,
        area.bottom() - cat_height - t.spacing.small - button,
        (area.w - t.padding.small * 2.0).max(1.0),
        button,
    );
    super::widgets::media_transport(ui, controls, accent);

    if let Some((frame, cat)) = cat.filter(|_| cat_height > 1.0) {
        let cat_h = cat_height;
        let cat_w = cat_h * cat.width as f32 / cat.height as f32;
        let cat_rect = Rect::new(
            area.center().0 - cat_w * 0.5,
            area.bottom() - cat_h,
            cat_w,
            cat_h,
        );
        ui.p.image(
            state::image_key(&format!(
                "dashboard-bongo-cat:{}:{frame}",
                ui.state.dashboard_mascot_version
            )),
            cat,
            cat_rect,
            0.0,
        );
    }
}

fn dashboard_cat_frame(
    now: Instant,
    selected: &[Arc<norbanner_shell::icons::IconImage>],
) -> Option<(usize, &norbanner_shell::icons::IconImage)> {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    let epoch = *EPOCH.get_or_init(|| now);
    if !selected.is_empty() {
        let frame = (now.saturating_duration_since(epoch).as_millis() / 100
            % selected.len() as u128) as usize;
        return Some((frame, selected[frame].as_ref()));
    }
    static FRAMES: OnceLock<Option<([norbanner_shell::icons::IconImage; 2], Instant)>> =
        OnceLock::new();
    let (frames, fallback_epoch) = FRAMES
        .get_or_init(|| {
            let first = norbanner_shell::imagery::decode(
                include_bytes!("../../assets/bongocat-frame-0.png"),
                200,
                200 * 126,
            )?;
            let second = norbanner_shell::imagery::decode(
                include_bytes!("../../assets/bongocat-frame-1.png"),
                200,
                200 * 126,
            )?;
            Some(([first, second], now))
        })
        .as_ref()?;
    let frame = (now.saturating_duration_since(*fallback_epoch).as_millis() / 100 % 2) as usize;
    Some((frame, &frames[frame]))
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
                pal.primary_container
                    .with_alpha(theme::WORKSPACE_ACTIVE_ALPHA)
            } else {
                pal.surface_container_high.with_alpha(theme::TILE_ALPHA)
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
                pal.on_primary_container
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
        // App marks are the main content of this page. The former 8.5% row
        // height cap made them look like toolbar icons on a mostly empty card.
        let icon = (card.w * 0.30)
            .min(card.h * 0.15)
            .max(t.icon.large)
            .min(card.w * 0.32);
        let step = icon + t.spacing.medium;
        let cols = ((card.w - t.padding.large * 2.0 + t.spacing.small) / step)
            .floor()
            .max(1.0) as usize;
        let grid_y = card.y + t.padding.large * 2.0 + t.font.normal * 2.0;
        let available_h = (card.bottom() - t.padding.large - grid_y).max(icon);
        let rows = ((available_h + t.spacing.small) / step).floor().max(0.0) as usize;
        let visible_count = cols.saturating_mul(rows).min(apps.len());
        let grid_cols = visible_count.min(cols).max(1);
        let grid_w = grid_cols as f32 * step - t.spacing.small;
        let grid_x = card.center().0 - grid_w / 2.0;
        for (n, app) in apps.iter().take(visible_count).enumerate() {
            let col = n % cols;
            let row = n / cols;
            let x = grid_x + col as f32 * step;
            let y = grid_y + row as f32 * step;
            let tile = Rect::new(x, y, icon, icon);
            let action = if app.windows.is_empty() {
                Action::Launch(app.app_id.clone())
            } else {
                Action::ActivateApp {
                    desktop: index,
                    windows: app.windows.clone(),
                }
            };
            ui.p.rect(
                tile,
                t.rounding.medium,
                pal.surface_container_high.with_alpha(theme::TILE_ALPHA),
            );
            ui.button(tile, t.rounding.medium, pal.on_surface, action);
            if let Some(image) = ui.state.icons.get(&app.app_id) {
                ui.p.image_fit(
                    state::image_key(&app.app_id),
                    &image,
                    tile.inset(t.padding.medium),
                );
            } else {
                let (cx, cy) = tile.center();
                ui.p.circle(cx, cy, icon * 0.18, pal.outline);
            }
        }
        if apps.len() > visible_count {
            ui.p.text(
                &format!("+{}", apps.len() - visible_count),
                Rect::new(
                    card.x + t.padding.small,
                    card.bottom() - t.font.small * 1.4,
                    card.w - t.padding.small * 2.0,
                    t.font.small * 1.4,
                ),
                TextStyle::new(t.font.small).center(),
                if selected {
                    pal.on_primary_container
                } else {
                    pal.on_surface_variant
                },
            );
        }
    }
}

=======
    resources_card(ui, resources);
    media_card(ui, media);
}

>>>>>>> v0.1.88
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
    let system_name = norbanner_shell::system::windows_name();
    let system_build = norbanner_shell::system::windows_build_number();
    let system_title = system_name.as_deref().unwrap_or_default();
    let system_line = TextStyle::new(t.font.smaller * 0.86).weight(600.0);
    let build_title = system_build.map(|build| format!("{} {build}", text().os_build));
    let build_line = TextStyle::new(t.font.smaller * 0.84);
    let label_w = ui.p.measure(system_title, system_line).0.max(
        build_title
            .as_deref()
            .map_or(0.0, |s| ui.p.measure(s, build_line).0),
    );
    let chip_w = if system_name.is_some() {
        (label_w + t.icon.small + t.padding.medium * 3.0).clamp(
            t.dash_date_width * 0.8,
            (rect.w * 0.4).max(t.dash_date_width * 0.8),
        )
    } else {
        0.0
    };
    let chip = Rect::new(
        rect.right() - t.padding.large - chip_w,
        rect.y + t.padding.medium,
        chip_w,
        rect.h - t.padding.medium * 2.0,
    );
    if chip_w > 0.0 {
        ui.p.rect(
            chip,
            t.rounding.medium,
            pal.surface_container_high.with_alpha(theme::TILE_ALPHA),
        );
        ui.p.icon(
            icons::SETTINGS,
            chip.x + t.padding.medium + t.icon.small / 2.0,
            chip.center().1,
            t.icon.small,
            0.0,
            pal.primary,
        );
        let text_x = chip.x + t.padding.medium * 2.0 + t.icon.small;
        let text_w = (chip.right() - t.padding.small - text_x).max(1.0);
        ui.p.text(
            system_name.as_deref().unwrap_or_default(),
            Rect::new(text_x, chip.y + chip.h * 0.24, text_w, t.font.normal * 1.4),
            system_line,
            pal.on_surface,
        );
        if system_build.is_some() {
            ui.p.text(
                build_title.as_deref().unwrap_or_default(),
                Rect::new(text_x, chip.y + chip.h * 0.54, text_w, t.font.smaller * 1.3),
                build_line,
                pal.on_surface_variant,
            );
        }
    }
    let right = if chip_w > 0.0 {
        chip.x - t.spacing.medium
    } else {
        rect.right() - t.padding.large
    };
    let w = (right - x).max(1.0);
    let name = ui.state.user_name.clone();
    let name_h = t.font.large * 1.5;
    let uptime = format_uptime(cached_uptime(ui.now));
    let mut uptime_font = t.font.smaller * 1.05;
    while uptime_font > t.font.small && ui.p.measure(&uptime, TextStyle::new(uptime_font)).0 > w {
        uptime_font = (uptime_font * 0.9).max(t.font.small);
    }
    let uptime_h = uptime_font * 1.5;
    let group_h = name_h + t.spacing.small + uptime_h;
    let group_y = rect.y + (rect.h - group_h) / 2.0;
    ui.p.text(
        &name,
        Rect::new(x, group_y, w, name_h),
        TextStyle::new(t.font.large).weight(500.0),
        pal.on_surface,
    );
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
        TextStyle::new(uptime_font),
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
    match ui.config.dashboard.performance_style.as_str() {
        "tiles" => resources_tiles(ui, rect, dash),
        "caelestia" => resources_caelestia(ui, rect, dash),
        _ => resources_rings(ui, rect, dash),
    }
}

fn resources_tiles(ui: &mut Ui, rect: Rect, dash: &DashState) {
    let t = *ui.t;
    let pal = *ui.pal;
    ui.card(rect, t.rounding.extra_large);
    let usage = ui.state.usage;
<<<<<<< HEAD
    let targets = [
        usage.cpu_available.then_some(usage.cpu.clamp(0.0, 1.0)),
        (usage.memory_total > 0).then_some(usage.memory().clamp(0.0, 1.0)),
        (usage.disk_total > 0).then_some(usage.disk().clamp(0.0, 1.0)),
    ];
    let values = dash.performance_values(targets, ui.now);
    let details = [
        String::new(),
        usage_pair_short(usage.memory_used, usage.memory_total),
        usage_pair_short(usage.disk_used, usage.disk_total),
    ];
    let labels = [text().cpu, text().memory, text().storage];
    let colors = [
        pal.primary,
        if targets[1].is_some_and(|v| v >= theme::PERFORMANCE_MEMORY_WARNING) {
            pal.error
        } else {
            pal.secondary
        },
        if targets[2].is_some_and(|v| v >= theme::PERFORMANCE_STORAGE_WARNING) {
            pal.error
        } else {
            pal.tertiary
        },
    ];
    let area = rect.inset(t.padding.medium);
    let gap = t.spacing.medium;
    let col_w = (area.w - gap * 2.0) / 3.0;
    for index in 0..3 {
        let col = Rect::new(area.x + index as f32 * (col_w + gap), area.y, col_w, area.h);
        ui.p.rect(
            col,
            t.rounding.large,
            pal.surface_container_high.with_alpha(theme::TILE_ALPHA),
        );
        let accent = colors[index];
        ui.p.text(
            labels[index],
            Rect::new(
                col.x + t.padding.medium,
                col.y + t.padding.medium,
                col.w - t.padding.medium * 2.0,
                t.font.normal * 1.5,
            ),
            TextStyle::new(t.font.normal).weight(600.0),
            pal.on_surface,
        );
        let pct = values[index].map_or_else(|| "—".to_string(), |v| format!("{:.0}%", v * 100.0));
        let pct_y = col.y + col.h * 0.34;
        ui.p.text(
            &pct,
            Rect::new(
                col.x + t.padding.medium,
                pct_y,
                col.w - t.padding.medium * 2.0,
                t.font.large * 1.8,
            ),
            TextStyle::new(t.font.large * 1.25).weight(650.0).center(),
            accent,
        );
        ui.p.text(
            &details[index],
            Rect::new(
                col.x + t.padding.medium,
                pct_y + t.font.large * 1.8,
                col.w - t.padding.medium * 2.0,
                t.font.smaller * 1.5,
            ),
            TextStyle::new(t.font.smaller).center(),
            pal.on_surface_variant,
        );
        let bar = Rect::new(
            col.x + t.padding.medium,
            col.bottom() - t.padding.large - t.dash_progress,
            col.w - t.padding.medium * 2.0,
            t.dash_progress,
        );
        ui.p.rect(bar, bar.h / 2.0, pal.on_surface.with_alpha(0.14));
        if let Some(value) = values[index]
            && value > 0.0
        {
            ui.p.rect(
=======
    let meters = [
        (icons::MEMORY, usage.cpu, pal.primary),
        (icons::MEMORY_ALT, usage.memory(), pal.secondary),
        (icons::HARD_DRIVE, usage.disk(), pal.tertiary),
    ];
    let area = rect.inset(t.padding.large);
    let column = area.w / 3.0;
    let bar_w = t.dash_progress * 1.6;
    let icon_h = t.icon.medium;
    let icon_gap = t.spacing.small;
    let percent_h = t.font.small * 1.6;
    for (i, (glyph, value, colour)) in meters.into_iter().enumerate() {
        let x = area.x + column * i as f32 + (column - bar_w) / 2.0;
        let track = Rect::new(
            x,
            area.y + percent_h,
            bar_w,
            (area.h - icon_h - icon_gap - percent_h).max(0.0),
        );
        ui.p.rect(track, t.full, ui.layer);
        let filled = track.h * value.clamp(0.0, 1.0);
        if filled > 0.5 {
            ui.p.rect_gradient(
>>>>>>> v0.1.88
                Rect::new(
                    bar.x,
                    bar.y,
                    (bar.w * value.clamp(0.0, 1.0)).max(bar.h),
                    bar.h,
                ),
                bar.h / 2.0,
                accent,
            );
        }
<<<<<<< HEAD
=======
        let cx = x + bar_w / 2.0;
        let percent = format!("{}%", (value * 100.0).round() as u32);
        let style = TextStyle::new(t.font.small).center();
        // Shrink the number instead of letting it run into the next meter.
        let (text_w, _) = ui.p.measure(&percent, style);
        let room = column - t.padding.small;
        let style = if text_w > room {
            TextStyle::new(t.font.small * (room / text_w).max(0.6)).center()
        } else {
            style
        };
        ui.p.text(
            &percent,
            Rect::new(area.x + column * i as f32, area.y, column, percent_h),
            style,
            pal.on_surface_variant,
        );
        // The icon alone names the meter: the card is too narrow for the
        // long localized labels, which used to be cut off.
        let icon_y = area.bottom() - icon_h / 2.0;
        ui.p.icon(glyph, cx, icon_y, t.icon.medium, 0.0, colour);
>>>>>>> v0.1.88
    }
}

/// A compact Caelestia-inspired mosaic: CPU and memory summaries above a
/// full-width storage gauge. It only shows metrics the shell actually reads.
fn resources_caelestia(ui: &mut Ui, rect: Rect, dash: &DashState) {
    let t = *ui.t;
    let pal = *ui.pal;
    ui.card(rect, t.rounding.extra_large);
    let usage = ui.state.usage;
    let targets = [
        usage.cpu_available.then_some(usage.cpu.clamp(0.0, 1.0)),
        (usage.memory_total > 0).then_some(usage.memory().clamp(0.0, 1.0)),
        (usage.disk_total > 0).then_some(usage.disk().clamp(0.0, 1.0)),
    ];
    let values = dash.performance_values(targets, ui.now);
    let details = [
        String::new(),
        usage_pair_short(usage.memory_used, usage.memory_total),
        usage_pair_short(usage.disk_used, usage.disk_total),
    ];
    let labels = [text().cpu, text().memory, text().storage];
    let colors = [
        pal.primary,
        if targets[1].is_some_and(|v| v >= theme::PERFORMANCE_MEMORY_WARNING) {
            pal.error
        } else {
            pal.secondary
        },
        if targets[2].is_some_and(|v| v >= theme::PERFORMANCE_STORAGE_WARNING) {
            pal.error
        } else {
            pal.tertiary
        },
    ];
    let area = rect.inset(t.padding.medium);
    let gap = t.spacing.medium;
    let top_h = (area.h - gap) * 0.48;
    let small_w = (area.w - gap) / 2.0;
    for index in 0..2 {
        let panel = Rect::new(
            area.x + index as f32 * (small_w + gap),
            area.y,
            small_w,
            top_h,
        );
        performance_mosaic_panel(
            ui,
            panel,
            labels[index],
            values[index],
            &details[index],
            colors[index],
        );
    }
    let storage = Rect::new(area.x, area.y + top_h + gap, area.w, area.h - top_h - gap);
    performance_mosaic_panel(ui, storage, labels[2], values[2], &details[2], colors[2]);
}

fn performance_mosaic_panel(
    ui: &mut Ui,
    rect: Rect,
    label: &str,
    value: Option<f32>,
    detail: &str,
    accent: norbanner_theme::Color,
) {
    let t = *ui.t;
    let pal = *ui.pal;
    ui.p.rect(
        rect,
        t.rounding.large,
        pal.surface_container_high.with_alpha(theme::TILE_ALPHA),
    );
    let horizontal = rect.w > rect.h * 1.35;
    let diameter = if horizontal {
        (rect.h * 0.68).min(rect.w * 0.25)
    } else {
        (rect.w * 0.52).min(rect.h * 0.5)
    }
    .max(t.icon.medium * 1.5);
    let stroke = (diameter * 0.075).max(3.0);
    let (cx, cy) = if horizontal {
        (rect.x + t.padding.large + diameter / 2.0, rect.center().1)
    } else {
        (rect.center().0, rect.y + t.padding.medium + diameter / 2.0)
    };
    let radius = (diameter - stroke) / 2.0;
    let sweep = theme::PERFORMANCE_RING_SWEEP;
    let start = (std::f32::consts::TAU - sweep) / 2.0;
    ui.p.arc(
        cx,
        cy,
        radius,
        start,
        sweep,
        stroke,
        accent.with_alpha(theme::PERFORMANCE_RING_TRACK_ALPHA),
    );
    if let Some(value) = value {
        ui.p.arc(
            cx,
            cy,
            radius,
            start,
            sweep * value.clamp(0.0, 1.0),
            stroke,
            accent,
        );
    }
    let percent = value.map_or_else(|| "—".to_string(), |v| format!("{:.0}%", v * 100.0));
    ui.p.text(
        &percent,
        Rect::new(
            cx - radius * 0.72,
            cy - t.font.normal * 0.6,
            radius * 1.44,
            t.font.normal * 1.3,
        ),
        TextStyle::new(t.font.normal * 0.95).weight(650.0).center(),
        accent,
    );
    let (text_x, text_y, text_w) = if horizontal {
        (
            cx + diameter * 0.55,
            rect.y + rect.h * 0.25,
            (rect.right() - cx - diameter * 0.65 - t.padding.small).max(1.0),
        )
    } else {
        (
            rect.x + t.padding.small,
            cy + diameter * 0.58,
            rect.w - t.padding.small * 2.0,
        )
    };
    let label_style = TextStyle::new(t.font.normal).weight(600.0);
    let detail_style = TextStyle::new(t.font.smaller);
    ui.p.text(
        label,
        Rect::new(text_x, text_y, text_w, t.font.normal * 1.35),
        if horizontal {
            label_style
        } else {
            label_style.center()
        },
        pal.on_surface,
    );
    if !detail.is_empty() {
        ui.p.text(
            detail,
            Rect::new(
                text_x,
                text_y + t.font.normal * 1.3,
                text_w,
                t.font.smaller * 1.4,
            ),
            if horizontal {
                detail_style
            } else {
                detail_style.center()
            },
            pal.on_surface_variant,
        );
    }
}

fn resources_rings(ui: &mut Ui, rect: Rect, dash: &DashState) {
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
    let accents = [
        pal.primary,
        if targets[1].is_some_and(|v| v >= theme::PERFORMANCE_MEMORY_WARNING) {
            pal.error
        } else {
            pal.secondary
        },
        if targets[2].is_some_and(|v| v >= theme::PERFORMANCE_STORAGE_WARNING) {
            pal.error
        } else {
            pal.tertiary
        },
    ];
    let labels = [s.cpu, s.memory, s.storage];
    let details = [
        String::new(),
        usage_pair_short(usage.memory_used, usage.memory_total),
        usage_pair_short(usage.disk_used, usage.disk_total),
    ];

    let area = rect.inset(t.padding.medium);
    let gap = t.spacing.small;
    let usable_w = (area.w - gap * 2.0).max(1.0);
    let widths = [usable_w * 0.30, usable_w * 0.40, usable_w * 0.30];
    let ring_sweep = theme::PERFORMANCE_RING_SWEEP;
    let ring_start = (std::f32::consts::TAU - ring_sweep) / 2.0;
    let mut x = area.x;

    for index in 0..3 {
        let featured = index == 1;
        let column = Rect::new(x, area.y, widths[index], area.h);
        x += widths[index] + gap;
        let diameter = if featured {
            (column.w * 0.78).min(area.h * 0.68)
        } else {
            (column.w * 0.78).min(area.h * 0.62)
        };
        let stroke = (diameter * 0.064).max(4.0);
        let radius = (diameter - stroke) / 2.0;
        let cx = column.center().0;
        let cy = area.y + area.h * 0.48;
        let accent = accents[index];

        // One open circular gauge per metric, with rounded ends and no
        // duplicate horizontal meter competing with the main graphic.
        ui.p.arc(
            cx,
            cy,
            radius,
            ring_start,
            ring_sweep,
            stroke,
            accent.with_alpha(theme::PERFORMANCE_RING_TRACK_ALPHA),
        );
        if let Some(value) = values[index] {
            ui.p.arc(
                cx,
                cy,
                radius,
                ring_start,
                ring_sweep * value.clamp(0.0, 1.0),
                stroke,
                accent,
            );
        }

        let main = values[index].map_or_else(|| "—".to_string(), |v| format!("{:.0}%", v * 100.0));
        ui.p.text(
            &main,
            Rect::new(
                cx - radius * 0.78,
                cy - t.font.large * 0.52,
                radius * 1.56,
                t.font.large * 1.3,
            ),
            TextStyle::new(if featured {
                t.font.large * 1.1
            } else {
                t.font.normal * 1.15
            })
            .weight(600.0)
            .center(),
            accent,
        );
        ui.p.text(
            labels[index],
            Rect::new(
                cx - radius * 0.72,
                cy + t.font.large * 0.55,
                radius * 1.44,
                t.font.normal * 1.4,
            ),
            TextStyle::new(t.font.normal * 0.95).center(),
            pal.on_surface,
        );
        if !details[index].is_empty() {
            ui.p.text(
                &details[index],
                Rect::new(
                    column.x + t.padding.small,
                    cy + radius + t.spacing.small,
                    column.w - t.padding.small * 2.0,
                    t.font.smaller * 1.3,
                ),
                TextStyle::new(t.font.smaller * 0.82).center(),
                pal.on_surface_variant,
            );
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
<<<<<<< HEAD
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
    fn tabs_follow_settings_and_never_become_empty() {
        let mut config = norbanner_config::Config::default();
        config.dashboard.sections = vec!["weather".into(), "terminal".into()];
        assert_eq!(visible_pages(&config), [Page::Weather, Page::Terminal]);
        config.dashboard.sections.clear();
        assert_eq!(visible_pages(&config), [Page::Dashboard]);
    }

    #[test]
    fn category_selection_animates_the_page_change() {
=======
    fn page_selection_animates_the_page_change() {
>>>>>>> v0.1.88
        let now = Instant::now();
        let mut dash = DashState::default();

        dash.select(Page::Weather, now);

        assert_eq!(dash.page, Page::Weather);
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
