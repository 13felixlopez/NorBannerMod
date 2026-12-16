//! The bubble of an app folder from the bar (Games, Office…): its apps as a
//! grid of icons with their names, opened beside the folder's tile.

use norbanner_core::geom::Rect;

use crate::{
    actions::Action,
    icons,
    render::paint::TextStyle,
    state::image_key,
    strings::word,
    ui::{Ctx, Ui},
};

/// Apps per row in the bubble.
const COLUMNS: usize = 4;

fn cell(ctx: &Ctx) -> f32 {
    (ctx.t.bar_inner * 1.7).round()
}

fn header_height(ctx: &Ctx) -> f32 {
    ctx.t.font.normal * 2.4
}

/// The bubble's size for a folder holding `apps` apps.
pub fn size(ctx: &Ctx, apps: usize) -> (f32, f32) {
    let t = ctx.t;
    let cell = cell(ctx);
    let columns = apps.clamp(1, COLUMNS) as f32;
    let rows = apps.div_ceil(COLUMNS).max(1) as f32;
    let w = (columns * cell).max(cell * 2.6) + t.padding.medium * 2.0;
    let h = header_height(ctx) + rows * cell + t.padding.medium * 2.0;
    (w, h)
}

/// The name of the app `id`: the Start menu's, else the file's.
fn app_name(ui: &Ui, id: &str) -> String {
    ui.state
        .apps
        .iter()
        .find(|a| a.id.eq_ignore_ascii_case(id))
        .map(|a| a.name.clone())
        .or_else(|| ui.state.icons.name(id))
        .unwrap_or_else(|| {
            let file = id.rsplit(['\\', '/']).next().unwrap_or(id);
            file.rsplit_once('.')
                .map_or(file, |(stem, _)| stem)
                .to_string()
        })
}

pub fn draw(ui: &mut Ui, rect: Rect, folder: Option<&norbanner_config::BarFolder>) {
    let Some(folder) = folder else { return };
    let t = *ui.t;
    let pal = *ui.pal;
    let ctx = ui.ctx();
    let header_h = header_height(&ctx);
    let cell = cell(&ctx);
    let area = rect.inset(t.padding.medium);

    // Header: the folder's icon and name.
    let glyph = t.icon.small;
    ui.p.icon(
        icons::FOLDER,
        area.x + t.padding.small + glyph / 2.0,
        area.y + header_h / 2.0,
        glyph,
        1.0,
        pal.primary,
    );
    let name_x = area.x + t.padding.small + glyph + t.spacing.medium;
    ui.p.text(
        &folder.name,
        Rect::new(name_x, area.y, area.right() - name_x, header_h),
        TextStyle::new(t.font.normal).weight(700.0),
        pal.primary,
    );

    let top = area.y + header_h;
    if folder.apps.is_empty() {
        // Nothing yet: how to fill it.
        ui.p.text(
            word("folder_empty"),
            Rect::new(area.x, top, area.w, cell).inset(t.padding.small),
            TextStyle::new(t.font.small).center().wrap(),
            pal.on_surface_variant,
        );
        return;
    }
    let icon_side = cell * 0.46;
    let label = TextStyle::new(t.font.smaller * 0.92).center();
    for (k, id) in folder.apps.iter().enumerate() {
        let (col, row) = ((k % COLUMNS) as f32, (k / COLUMNS) as f32);
        let tile = Rect::new(area.x + col * cell, top + row * cell, cell, cell).inset(2.0);
        ui.button(
            tile,
            t.rounding.small,
            pal.on_surface,
            Action::Launch(id.clone()),
        );
        let (cx, _) = tile.center();
        let icon = Rect::new(
            cx - icon_side / 2.0,
            tile.y + tile.h * 0.12,
            icon_side,
            icon_side,
        );
        if let Some(image) = ui.state.icons.get(id) {
            ui.p.image_fit(image_key(id), &image, icon);
        } else {
            ui.p.icon(
                icons::APPS,
                cx,
                icon.center().1,
                icon_side * 0.8,
                0.0,
                pal.outline,
            );
        }
        let name = app_name(ui, id);
        ui.p.text(
            &name,
            Rect::new(
                tile.x + 2.0,
                icon.bottom() + tile.h * 0.06,
                tile.w - 4.0,
                tile.bottom() - icon.bottom(),
            ),
            label,
            pal.on_surface,
        );
    }
}
