//! The neon frame: a soft light along the edge of the windows' area, in
//! the playing song's cover colour, beating with the music. Off in the
//! settings (Appearance → neon frame), or while nothing plays.

use norbanner_core::geom::Rect;
use norbanner_theme::Color;

use crate::ui::Ui;

/// Draws it inside `inner` (the windows' area, with its rounding).
pub fn draw(ui: &mut Ui, inner: Rect, radius: f32, full: Rect) {
    if !ui.config.appearance.neon_frame {
        return;
    }
    // No frame around the windows: nothing to light.
    if (inner.x - full.x).abs() < 0.5
        && (inner.y - full.y).abs() < 0.5
        && (inner.w - full.w).abs() < 0.5
        && (inner.h - full.h).abs() < 0.5
    {
        return;
    }
    let playing = ui.state.media.as_ref().is_some_and(|t| t.playing);
    let Some(colour) = ui.state.cover_color else {
        return;
    };
    if !playing {
        return;
    }
    let sound = ui.state.spectrum;
    // Subtle at rest; the beats and the loud parts light it up.
    let energy = (sound.level * 0.7 + sound.beat * 0.55).clamp(0.0, 1.0);
    let strength = 0.22 + 0.55 * energy;
    let core = colour.mix(Color::rgba(1.0, 1.0, 1.0, 1.0), 0.3);
    // The haze, fading inwards...
    const LAYERS: usize = 5;
    let reach = 2.5 + 3.5 * energy;
    for k in (0..LAYERS).rev() {
        let d = 1.0 + k as f32 * reach;
        let fade = 1.0 - k as f32 / LAYERS as f32;
        ui.p.outline(
            inner.inset(d),
            (radius - d).max(0.0),
            reach + 1.0,
            colour.with_alpha(strength * 0.16 * fade * fade),
        );
    }
    // ...and the tube itself, on the edge.
    ui.p.outline(inner.inset(0.75), radius, 1.5, core.with_alpha(strength));
}
