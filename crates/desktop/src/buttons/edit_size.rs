//! "Size", at the top of a chosen button's column: one choice for each size the
//! button can have, each with a small drawing of it (a 2 by 2 block of squares,
//! the used ones full) and its words under it. A press acts at once: the button
//! takes the size and only what is in its way moves (`tiles::resized`), in one
//! write. Tab reaches the choices, the arrows choose.

use deck_host::macros::MacroStore;
use deck_host::macros::tiles::{self, Size};
use eframe::egui::{Align2, Event, Id, Key, Rect, Role, Sense, Ui, WidgetInfo, pos2, vec2};

use super::edit_parts;
use super::model::Item;
use super::places::Cells;
use super::size_base::{self, Layout};
use super::way::parts::{CARD_FACE, CARD_HOVER, CARD_SIDE};
use super::{ButtonsView, Snapshot};
use crate::look::colors::{BLUE, INK, TEXT};
use crate::look::{fonts, key};

/// A choice: 58 points high with its lip, as in the mock-up, the column has little room.
const CHOICE_HEIGHT: f32 = 58.0;
const CHOICE_GAP: f32 = 8.0;
const CORNER: f32 = 12.0;
const LIP: f32 = 3.0;
/// The drawing: squares of 7 points with 2.5 between, from 7 points under the top.
const SQUARE: f32 = 7.0;
const SQUARE_GAP: f32 = 2.5;
const DRAWING_TOP: f32 = 7.0;
const WORDS_SIZE: f32 = 13.0;
const WORDS_BOTTOM: f32 = 9.0;

/// The words of a size: "2 x 1".
pub(super) fn words(size: Size) -> String {
    format!("{} x {}", size.wide, size.high)
}

/// The name of a choice for a screen reader: "Size, 2 x 1".
fn name(size: Size) -> String {
    format!("Size, {}", words(size))
}

/// The id of a choice, which the keyboard finds it by.
fn choice_id(size: Size) -> Id {
    Id::NULL.with(name(size))
}

impl ButtonsView {
    /// The Size row of the chosen button, when it can have more than one size.
    pub(super) fn size_row(&mut self, ui: &mut Ui, snap: &Snapshot, store: &MacroStore) {
        let Some(Item::Stored(id)) = self.edit.item.clone() else {
            return;
        };
        let Some(definition) = snap.definition(&id) else {
            return;
        };
        let sizes = tiles::sizes_for(definition);
        if sizes.len() < 2 {
            return;
        }
        let items = self.page_items(snap);
        let Some(index) = items
            .iter()
            .position(|item| *item == Item::Stored(id.clone()))
        else {
            return;
        };
        let tile_list = Self::tiles_of(snap, &items);
        let stored = Cells::of(&tile_list);
        let chosen = tile_list[index].size;

        edit_parts::label(ui, "Size");
        let row = edit_parts::row(ui, CHOICE_HEIGHT);
        let count = sizes.len() as f32;
        let width = (row.width() - CHOICE_GAP * (count - 1.0)) / count;
        // The choice that had the keyboard last frame: an arrow goes from it. egui may
        // already have moved the focus on, so the arrow is read from the events.
        let focus_key = Id::NULL.with("buttons-size-focus");
        let before: Option<usize> = ui
            .ctx()
            .data(|d| d.get_temp::<Option<usize>>(focus_key))
            .flatten();
        let step = arrow_step(ui);
        let mut asked: Option<(usize, bool)> = None;
        for (i, &size) in sizes.iter().enumerate() {
            let at = Rect::from_min_size(
                row.min + vec2(i as f32 * (width + CHOICE_GAP), 0.0),
                vec2(width, CHOICE_HEIGHT),
            );
            let response = ui.interact(at, choice_id(size), Sense::click());
            key::keep_arrows(ui, &response);
            let keys = response.has_focus() && key::keyboard_in_use(ui);
            paint(ui, at, size, size == chosen, response.hovered(), keys);
            let label = name(size);
            response.widget_info(|| {
                WidgetInfo::selected(Role::RadioButton, true, size == chosen, label.clone())
            });
            if response.clicked() {
                asked = Some((i, false));
            }
        }
        if let (Some(from), true) = (before, step != 0) {
            let to = (from as i32 + step).clamp(0, sizes.len() as i32 - 1) as usize;
            if to != from {
                asked = Some((to, true));
            }
        }
        ui.add_space(super::edit::GAP);

        let mut focus = before;
        if let Some((to, by_keys)) = asked
            && sizes[to] != chosen
        {
            let now = Layout {
                sizes: tile_list.iter().map(|tile| tile.size).collect(),
                places: stored.places.clone(),
            };
            let page = self.open.clone().unwrap_or_default();
            let base = size_base::for_press(self.size_base.as_ref(), &page, &id, &now);
            let after = size_base::pressed(&base, index, sizes[to]);
            match self.write_places(store, &items, &after.sizes, &after.places) {
                Ok(()) => {
                    self.size_base = Some(size_base::Base {
                        written: after,
                        ..base
                    });
                    if by_keys {
                        focus = Some(to);
                    }
                }
                Err(error) => self.notice(format!("Could not save that. {error}"), snap.clock),
            }
        }
        if let Some(to) = focus {
            // The keys stay with the choice they chose, also when it is chosen by them.
            ui.ctx()
                .memory_mut(|m| m.request_focus(choice_id(sizes[to])));
        }
        let now_focused = ui.ctx().memory(|m| m.focused());
        let kept = sizes
            .iter()
            .position(|&size| Some(choice_id(size)) == now_focused);
        ui.ctx()
            .data_mut(|d| d.insert_temp(focus_key, kept.or(focus)));
    }
}

/// The arrows pressed this frame, as steps: one to the right or down, minus one to the left or up.
fn arrow_step(ui: &Ui) -> i32 {
    ui.input(|input| {
        input
            .events
            .iter()
            .filter_map(|event| match event {
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if !modifiers.any() => match key {
                    Key::ArrowRight | Key::ArrowDown => Some(1),
                    Key::ArrowLeft | Key::ArrowUp => Some(-1),
                    _ => None,
                },
                _ => None,
            })
            .sum()
    })
}

/// One choice: its face, its drawing and its words. The chosen one is blue.
fn paint(ui: &Ui, at: Rect, size: Size, chosen: bool, hovered: bool, keys: bool) {
    let painter = ui.painter();
    let face = Rect::from_min_size(at.min, vec2(at.width(), at.height() - LIP));
    let (fill, side, ink) = if chosen {
        (BLUE.bright, BLUE.deep, INK)
    } else if hovered {
        (CARD_HOVER, CARD_SIDE, TEXT)
    } else {
        (CARD_FACE, CARD_SIDE, TEXT)
    };
    painter.rect_filled(face.translate(vec2(0.0, LIP)), key::corners(CORNER), side);
    painter.rect_filled(face, key::corners(CORNER), fill);
    if keys {
        key::outline(painter, face, CORNER);
    }
    let pitch = SQUARE + SQUARE_GAP;
    let block = 2.0 * SQUARE + SQUARE_GAP;
    let top_left = pos2(face.center().x - block / 2.0, face.top() + DRAWING_TOP);
    for row in 0..2u32 {
        for column in 0..2u32 {
            let square = Rect::from_min_size(
                top_left + vec2(column as f32 * pitch, row as f32 * pitch),
                vec2(SQUARE, SQUARE),
            );
            let used = column < size.wide && row < size.high;
            let colour = if used { ink } else { ink.gamma_multiply(0.3) };
            painter.rect_filled(square, 2.0, colour);
        }
    }
    painter.text(
        pos2(face.center().x, face.bottom() - WORDS_BOTTOM),
        Align2::CENTER_CENTER,
        words(size),
        fonts::medium(WORDS_SIZE),
        ink,
    );
}
