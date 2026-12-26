//! The Music and AI limits tiles on the deck of Your Decks. They only show: a press
//! on one chooses it, a drag moves it like any tile, and nothing on it acts. What
//! they show is the look of `look/media.rs` at rest, since the window reads no music
//! and no limits.

use deck_host::macros::MacroDefinition;
use deck_host::macros::registry::MacroKind;
use eframe::egui::{Painter, Rect, Role, Sense, Ui, WidgetInfo};

use super::Snapshot;
use super::deck::key_id;
use super::model::Item;
use crate::buttons::way::results;
use crate::look::media;

/// What a press on a media tile did this frame, for the deck.
#[derive(Default)]
pub(super) struct MediaOut {
    /// A click on the tile: it is chosen.
    pub clicked: bool,
    /// A press on the tile: a drag of it starts.
    pub pressed: bool,
}

/// The media tile of a stored button, when it is one.
pub(super) fn media_of<'a>(item: &Item, snap: &'a Snapshot) -> Option<&'a MacroDefinition> {
    let Item::Stored(id) = item;
    snap.definition(id).filter(|def| {
        matches!(
            def.kind,
            MacroKind::Music | MacroKind::Limits | MacroKind::Timer
        )
    })
}

/// Paints a media tile in `rect`, and reads what a press on it did. A chosen tile
/// has its outline.
pub(super) fn paint(
    ui: &mut Ui,
    rect: Rect,
    item: &Item,
    def: &MacroDefinition,
    chosen: bool,
) -> MediaOut {
    let response = ui.interact(rect, key_id(item), Sense::click_and_drag());
    let label = face(ui.painter(), rect, def, chosen);
    response.widget_info(|| WidgetInfo::labeled(Role::Group, true, label.clone()));
    let pressed = response.hovered() && ui.input(|input| input.pointer.primary_pressed());
    MediaOut {
        clicked: response.clicked(),
        pressed,
    }
}

/// Paints the look of a media tile in `rect`, and returns what a screen reader says of it.
/// Used alone for a lifted tile, which takes no press.
pub(super) fn face(painter: &Painter, rect: Rect, def: &MacroDefinition, chosen: bool) -> String {
    face_of(painter, rect, def.kind, def.limits.as_deref(), chosen)
}

/// The look of a tile of `kind` (`limits` names its provider) in `rect`, as the deck and
/// the way's preview draw it; returns what a screen reader says of it.
pub(crate) fn face_of(
    painter: &Painter,
    rect: Rect,
    kind: MacroKind,
    limits: Option<&str>,
    chosen: bool,
) -> String {
    let label = match kind {
        MacroKind::Limits => {
            // The head names the provider; a limit of no known provider is only "AI limits".
            match results::provider_name(limits) {
                Some(name) => {
                    media::paint_limits(painter, rect, name, media::periods(limits));
                    format!("AI limits, {name}")
                }
                None => {
                    media::paint_limits(painter, rect, "AI limits", media::periods(None));
                    "AI limits".to_string()
                }
            }
        }
        MacroKind::Timer => {
            media::paint_timer(painter, rect);
            "Timer, set one with a tap".to_string()
        }
        _ => {
            media::paint_music(painter, rect, media::MUSIC_REST);
            "Music, nothing playing".to_string()
        }
    };
    if chosen {
        media::outline(painter, rect, media::RADIUS);
    }
    label
}
