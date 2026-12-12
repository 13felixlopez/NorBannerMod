//! The animated weather section in the dashboard.

use std::time::Instant;

use norbanner_core::geom::Rect;

use crate::{render::paint::TextStyle, state::format_date, strings::word, ui::Ui};

fn temp(use_fahrenheit: bool, celsius: f32) -> String {
    let value = if use_fahrenheit {
        celsius * 9.0 / 5.0 + 32.0
    } else {
        celsius
    };
    format!("{:.0}°", value)
}

pub fn draw(ui: &mut Ui, rect: Rect) {
    let t = *ui.t;
    let pal = *ui.pal;
    ui.card(rect, t.rounding.large);
    let area = rect.inset(t.padding.large);

    let view = &ui.state.weather;
    if view.loading && view.report.is_none() {
        ui.p.text(
            word("weather_loading"),
            area,
            TextStyle::new(t.font.normal).weight(600.0).center(),
            pal.on_surface_variant,
        );
        return;
    }
    if let Some(error) = &view.error
        && view.report.is_none()
    {
        ui.p.text(
            error,
            area,
            TextStyle::new(t.font.small).wrap().center(),
            pal.error,
        );
        return;
    }
    let Some(report) = &view.report else {
        return;
    };

    let icon = Rect::new(area.x, area.y, area.w * 0.42, area.h * 0.52);
    condition(ui, icon, crate::weather::kind(report.code), report.is_day);

    let right = Rect::new(
        icon.right() + t.spacing.medium,
        area.y,
        area.right() - icon.right() - t.spacing.medium,
        icon.h,
    );
    ui.p.text(
        &temp(ui.config.services.use_fahrenheit, report.temperature),
        Rect::new(right.x, right.y, right.w, right.h * 0.64),
        TextStyle::new(t.font.extra_large * 1.15).weight(650.0),
        pal.on_surface,
    );
    ui.p.text(
        &report.location,
        Rect::new(right.x, right.y + right.h * 0.62, right.w, right.h * 0.38),
        TextStyle::new(t.font.small).weight(500.0),
        pal.on_surface_variant,
    );

    let forecast_y = icon.bottom() + t.spacing.medium;
    let forecast_h = area.bottom() - forecast_y;
    let count = report.forecast.len().min(5);
    if count == 0 {
        return;
    }
    let cell_w = area.w / count as f32;
    for (i, day) in report.forecast.iter().take(count).enumerate() {
        let cell = Rect::new(area.x + cell_w * i as f32, forecast_y, cell_w, forecast_h);
        let name = format_date(day.year, day.month, day.day, "ddd");
        ui.p.text(
            &name,
            Rect::new(cell.x, cell.y, cell.w, t.font.small * 1.4),
            TextStyle::new(t.font.smaller).weight(600.0).center(),
            pal.on_surface_variant,
        );
        let icon_h = cell.h * 0.45;
        let small = Rect::new(
            cell.x + cell.w * 0.25,
            cell.y + t.font.small * 1.5,
            cell.w * 0.5,
            icon_h,
        );
        condition(ui, small, crate::weather::kind(day.code), true);
        let high = temp(ui.config.services.use_fahrenheit, day.high);
        let low = temp(ui.config.services.use_fahrenheit, day.low);
        ui.p.text(
            &format!("{high} / {low}"),
            Rect::new(
                cell.x,
                small.bottom() + t.spacing.small,
                cell.w,
                t.font.smaller * 1.5,
            ),
            TextStyle::new(t.font.smaller).center(),
            pal.on_surface,
        );
    }
}

fn condition(ui: &mut Ui, rect: Rect, kind: crate::weather::Kind, is_day: bool) {
    let pal = *ui.pal;
    let (cx, cy) = rect.center();
    let size = rect.w.min(rect.h);
    let phase = weather_phase(ui.now);
    match kind {
        crate::weather::Kind::Clear => {
            let radius = size * 0.22;
            ui.p.circle(cx, cy, radius, pal.primary);
            for i in 0..8 {
                let angle = i as f32 / 8.0 * std::f32::consts::TAU + phase * 0.08;
                let (sin, cos) = angle.sin_cos();
                let a = radius * 1.45;
                let b = radius * 1.9;
                ui.p.line(
                    (cx + cos * a, cy + sin * a),
                    (cx + cos * b, cy + sin * b),
                    size * 0.025,
                    pal.primary,
                );
            }
            if !is_day {
                ui.p.circle(
                    cx + radius * 0.42,
                    cy - radius * 0.42,
                    radius * 0.78,
                    pal.surface,
                );
            }
        }
        crate::weather::Kind::PartlyCloudy => {
            ui.p.circle(cx - size * 0.12, cy - size * 0.12, size * 0.16, pal.primary);
            cloud(
                ui,
                cx + size * 0.08,
                cy + size * 0.08,
                size * 0.23,
                pal.secondary,
            );
        }
        crate::weather::Kind::Cloudy => {
            cloud(ui, cx, cy, size * 0.27, pal.secondary);
        }
        crate::weather::Kind::Fog => {
            for i in 0..3 {
                let y = cy - size * 0.12 + i as f32 * size * 0.12;
                ui.p.line(
                    (cx - size * 0.28, y),
                    (cx + size * 0.28, y),
                    size * 0.035,
                    pal.on_surface_variant,
                );
            }
        }
        crate::weather::Kind::Rain => {
            cloud(ui, cx, cy - size * 0.08, size * 0.25, pal.secondary);
            for i in 0..4 {
                let x = cx - size * 0.18 + i as f32 * size * 0.12;
                let drop = (phase * 0.8 + i as f32 * 0.18) % 1.0;
                let y = cy + size * 0.12 + drop * size * 0.18;
                ui.p.line(
                    (x, y),
                    (x - size * 0.035, y + size * 0.08),
                    size * 0.025,
                    pal.primary,
                );
            }
        }
        crate::weather::Kind::Snow => {
            cloud(ui, cx, cy - size * 0.08, size * 0.25, pal.secondary);
            for i in 0..5 {
                let x = cx - size * 0.2 + i as f32 * size * 0.1;
                let fall = (phase * 0.35 + i as f32 * 0.16) % 1.0;
                let y = cy + size * 0.12 + fall * size * 0.18;
                ui.p.circle(x, y, size * 0.022, pal.on_surface);
            }
        }
        crate::weather::Kind::Thunder => {
            cloud(ui, cx, cy - size * 0.08, size * 0.25, pal.secondary);
            let bolt = [
                (cx + size * 0.03, cy + size * 0.05),
                (cx - size * 0.04, cy + size * 0.16),
                (cx + size * 0.02, cy + size * 0.16),
                (cx - size * 0.04, cy + size * 0.31),
            ];
            for pair in bolt.windows(2) {
                ui.p.line(pair[0], pair[1], size * 0.045, pal.tertiary);
            }
        }
    }
}

fn cloud(ui: &mut Ui, cx: f32, cy: f32, radius: f32, colour: norbanner_theme::Color) {
    ui.p.circle(cx - radius * 0.55, cy, radius * 0.55, colour);
    ui.p.circle(cx, cy - radius * 0.25, radius * 0.72, colour);
    ui.p.circle(cx + radius * 0.55, cy, radius * 0.55, colour);
    ui.p.rect(
        Rect::new(cx - radius * 0.55, cy, radius * 1.1, radius * 0.55),
        radius * 0.27,
        colour,
    );
}

fn weather_phase(now: Instant) -> f32 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let start = *START.get_or_init(|| now);
    now.saturating_duration_since(start).as_secs_f32()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temperature_follows_the_user_unit() {
        assert_eq!(temp(false, 0.0), "0°");
        assert_eq!(temp(true, 0.0), "32°");
    }
}
