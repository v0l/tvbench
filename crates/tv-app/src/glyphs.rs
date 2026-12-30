use glasswork_core::geom::{Color, Rect};
use glasswork_render::Painter;
use glasswork_ui::Glyph;

pub use crate::theme::icon_color;

pub fn glyph_for(key: &str) -> Glyph {
    match key {
        "jellyfin" => Glyph::Wedge,
        "emby" => Glyph::Stack,
        "dlna" => Glyph::Broadcast,
        "radio" => Glyph::Radio,
        "folder" => Glyph::Folder,
        "live" => Glyph::Dish,
        "video" => Glyph::Screen,
        "audio" => Glyph::Speaker,
        "subtitles" => Glyph::Captions,
        "network" => Glyph::Signal,
        "remote" => Glyph::Handset,
        "updates" => Glyph::Update,
        "system" => Glyph::Gear,
        "accessibility" => Glyph::Person,
        "plugin" => Glyph::Plugin,
        _ => Glyph::Bars,
    }
}

pub fn icon_badge(p: &mut Painter, rect: Rect, key: &str) {
    glasswork_ui::glyph_badge(
        p,
        rect,
        glyph_for(key),
        icon_color(key),
        crate::theme::Hue::OnBadge.color(),
    );
}

pub fn skip_glyph(p: &mut Painter, rect: Rect, color: Color) {
    glasswork_ui::skip_badge(p, rect, color);
}
