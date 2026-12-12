//! The battery popout beside the bar's battery icon.

use norbanner_core::geom::Rect;
use norbanner_shell::system::Battery;

use crate::{
    actions::Action,
    render::paint::TextStyle,
    strings::word,
    ui::{Ctx, Ui},
};

fn status_key(battery: Battery) -> &'static str {
    if battery.charging {
        "battery_charging"
    } else {
        "battery_on_battery"
    }
}

fn saver_key(battery: Battery) -> &'static str {
    if battery.saver {
        "battery_saver"
    } else {
        "battery_saver_off"
    }
}

pub fn size(ctx: &Ctx) -> (f32, f32) {
    let t = ctx.t;
    (
        t.bar_inner * 6.0 + t.padding.large * 2.0,
        t.font.normal * 12.0 + t.padding.large * 2.0,
    )
}

pub fn draw(ui: &mut Ui, rect: Rect) {
    let Some(battery) = ui.state.battery else {
        return;
    };
    let t = *ui.t;
    let pal = *ui.pal;
    let area = rect.inset(t.padding.large);

    ui.p.rect(rect, t.full, pal.surface);

    ui.p.text(
        word("battery_title"),
        Rect::new(area.x, area.y, area.w, t.font.normal * 1.5),
        TextStyle::new(t.font.normal).weight(700.0),
        pal.on_surface,
    );

    let percent = format!("{}%", battery.percent);
    ui.p.text(
        &percent,
        Rect::new(
            area.x,
            area.y + t.font.normal * 1.7,
            area.w,
            t.font.normal * 2.3,
        ),
        TextStyle::new(t.font.normal * 2.0).weight(700.0),
        pal.on_surface,
    );

    let bar_y = area.y + t.font.normal * 4.25;
    let bar_h = t.font.small * 1.2;
    let bar = Rect::new(area.x, bar_y, area.w, bar_h);
    ui.p.rect(bar, bar_h / 2.0, ui.layer);
    let level = bar.w * f32::from(battery.percent.min(100)) / 100.0;
    if level > 0.0 {
        ui.p.rect_gradient(
            Rect::new(bar.x, bar.y, level, bar.h),
            bar_h / 2.0,
            pal.primary,
            pal.tertiary,
        );
    }

    let status_y = bar.bottom() + t.spacing.medium;
    ui.p.text(
        word(status_key(battery)),
        Rect::new(area.x, status_y, area.w, t.font.small * 1.4),
        TextStyle::new(t.font.small).weight(600.0),
        pal.on_surface_variant,
    );
    ui.p.text(
        word(saver_key(battery)),
        Rect::new(
            area.x,
            status_y + t.font.small * 1.4,
            area.w,
            t.font.small * 1.4,
        ),
        TextStyle::new(t.font.small),
        pal.on_surface_variant,
    );

    let button_h = t.font.normal * 2.6;
    let button = Rect::new(area.x, area.bottom() - button_h, area.w, button_h);
    ui.p.rect(button, button_h / 2.0, ui.layer);
    ui.p.outline(button, button_h / 2.0, 1.0, pal.primary.with_alpha(0.35));
    ui.button(
        button,
        button_h / 2.0,
        pal.primary,
        Action::OpenPowerSettings,
    );
    ui.p.text(
        word("battery_settings"),
        button,
        TextStyle::new(t.font.normal).weight(600.0).center(),
        pal.primary,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_labels_follow_battery_state() {
        let battery = Battery {
            percent: 50,
            charging: true,
            saver: false,
        };
        assert_eq!(status_key(battery), "battery_charging");
        assert_eq!(saver_key(battery), "battery_saver_off");

        let battery = Battery {
            charging: false,
            saver: true,
            ..battery
        };
        assert_eq!(status_key(battery), "battery_on_battery");
        assert_eq!(saver_key(battery), "battery_saver");
    }
}
