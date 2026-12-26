//! The keyboard in "Your Decks": finds where it is, does what `keys.rs` says a
//! key does, and keeps the white frame and the chosen thing the same: what has
//! the keyboard on the left is what is chosen, and so what the column changes.

use deck_host::macros::MacroStore;
use deck_host::macros::places::Place;
use deck_host::macros::tiles::stepped;
use eframe::egui::{Event, FocusDirection, Id, Key, Modifiers, Rect, Response, Ui};

use super::controls::{self, KeyRoute};
use super::deck_controls;
use super::keys::{self, Act, Board, Spot};
use super::model::Item;
use super::places::Cells;
use super::{ButtonsView, Snapshot, deck, tabs, widgets};
use crate::sections::Section;
use crate::sidebar;

#[derive(Default)]
pub struct Keyboard {
    /// What had the keyboard at the end of the last frame.
    focus: Option<Id>,
    /// The name field of the column is to take the keyboard.
    pub focus_name: bool,
    /// What is chosen is to take the keyboard.
    pub to_chosen: bool,
    /// The grid scrolls to the place with the keyboard.
    pub reveal: bool,
    /// Where the column on the right was drawn.
    pub column: Option<Rect>,
    /// A window or the way has just closed: for one frame more, nothing under it
    /// can take the keyboard.
    pub window_closing: bool,
    /// The control that gets the keyboard back from a closed window; when it is
    /// no longer drawn, the chosen button gets it.
    pub give_back: Option<Id>,
    /// The open deck's grid as it was drawn.
    pub cells: Cells,
    /// The control that has the keys (Enter gave them to it); Escape takes them back.
    pub turning: Option<Id>,
}

impl Keyboard {
    /// Puts the keyboard into a field that was asked for, with its `chars` all
    /// selected, once the press that asked is over.
    pub(super) fn focus_field(&mut self, ui: &Ui, field: &Response, chars: usize) {
        self.focus_name = false;
        widgets::focus_field(ui, field, chars, &mut self.focus_name);
    }
}

pub(super) fn add_id() -> Id {
    Id::NULL.with("buttons-add")
}

pub(super) fn free_id(place: Place) -> Id {
    Id::NULL.with(("buttons-free", place.row, place.column))
}

pub(super) fn new_button_id() -> Id {
    Id::NULL.with("buttons-new-button")
}

pub(super) fn undo_bar_id() -> Id {
    Id::NULL.with("buttons-undo")
}

/// The Undo button is a part of the bar.
pub(super) fn undo_id() -> Id {
    undo_bar_id().with("undo")
}

/// The keys the section knows.
const KEYS: [Key; 12] = [
    Key::ArrowLeft,
    Key::ArrowRight,
    Key::ArrowUp,
    Key::ArrowDown,
    Key::Enter,
    Key::Escape,
    Key::PageUp,
    Key::PageDown,
    Key::Home,
    Key::End,
    Key::N,
    Key::Delete,
];

fn typed(ui: &Ui) -> Option<(Key, Modifiers)> {
    ui.input(|input| {
        input.events.iter().find_map(|event| match event {
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if KEYS.contains(key) => Some((*key, *modifiers)),
            _ => None,
        })
    })
}

fn is_arrow(key: Key) -> bool {
    matches!(
        key,
        Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown
    )
}

fn focused(ui: &Ui) -> Option<Id> {
    ui.ctx().memory(|m| m.focused())
}

fn focus(ui: &Ui, id: Id) {
    ui.ctx().memory_mut(|m| m.request_focus(id));
}

impl ButtonsView {
    /// The white frame stands where the keyboard is: while it is on New button,
    /// New deck, All decks, Add, Undo or in the menu, neither a tab nor a button
    /// wears it.
    pub(super) fn frame_is_elsewhere(&self, ui: &Ui) -> bool {
        let others = [
            new_button_id(),
            tabs::new_deck_id(),
            tabs::all_decks_id(),
            add_id(),
            undo_id(),
        ];
        // Behind an open window or the way nothing wears the frame: what is
        // open has the keyboard.
        if self.window.is_some() || self.way.is_some() {
            return true;
        }
        let on_free = self.focused_free(ui).is_some();
        // The open list of all decks has the keyboard from the moment it opens.
        (self.all_decks.is_some()
            || on_free
            || focused(ui).is_some_and(|id| others.contains(&id) || sidebar::holds(id)))
            && crate::look::key::keyboard_in_use(ui)
    }

    /// The free place of the grid that has the keyboard.
    fn focused_free(&self, ui: &Ui) -> Option<Place> {
        let id = focused(ui)?;
        let mut free = self.keyboard.cells.free().into_iter();
        free.find(|place| free_id(*place) == id)
    }

    fn spot_of(&self, ui: &Ui, id: Option<Id>, items: &[Item]) -> Spot {
        let chosen = || {
            self.chosen
                .as_ref()
                .and_then(|chosen| items.iter().position(|item| item == chosen))
                .map_or(Spot::Tab, Spot::Cell)
        };
        let Some(id) = id else {
            return chosen();
        };
        if let Some(index) = items.iter().position(|item| deck::key_id(item) == id) {
            return Spot::Cell(index);
        }
        if id == add_id() {
            return Spot::Cell(items.len());
        }
        let mut free = self.keyboard.cells.free().into_iter();
        if let Some(place) = free.find(|place| free_id(*place) == id) {
            return Spot::Free(place);
        }
        if self
            .open
            .as_deref()
            .is_some_and(|open| tabs::tab_id(open) == id)
        {
            return Spot::Tab;
        }
        if id == tabs::all_decks_id() {
            return Spot::AllDecks;
        }
        if id == tabs::new_deck_id() {
            return Spot::NewDeck;
        }
        if id == undo_id() {
            return Spot::Undo;
        }
        // Whatever else is in the column or in the head moves by itself.
        let at = ui.ctx().read_response(id).map(|r| r.rect.center());
        match at {
            // Below the column's top: what stands above the section is not of it.
            // A part scrolled out of view lies below its foot.
            Some(at)
                if self
                    .keyboard
                    .column
                    .is_some_and(|c| c.x_range().contains(at.x) && at.y >= c.top()) =>
            {
                Spot::Column
            }
            _ if id == new_button_id() => Spot::Column,
            Some(_) => Spot::Elsewhere,
            None => chosen(),
        }
    }

    fn board(&self, ui: &Ui, snap: &Snapshot) -> Board {
        let open = self
            .open
            .as_ref()
            .and_then(|open| self.order.iter().position(|p| p == open));
        Board {
            decks: self.order.len(),
            open: open.unwrap_or(0),
            buttons: self.page_items(snap).len(),
            all_decks: self.tabs.crowded,
            undo: self.undo.is_some() && self.bar_showing(ui),
            typing: ui.ctx().text_edit_focused(),
            recording: self.edit.recording,
            held: self.held(),
        }
    }

    /// Does what the key of this frame asks, before the section is drawn.
    /// Returns true when the buttons or the decks may have changed.
    pub(super) fn keyboard_keys(
        &mut self,
        ui: &mut Ui,
        snap: &Snapshot,
        store: &MacroStore,
    ) -> bool {
        // A name being changed in its field has the keys: Esc keeps the old name and arrows
        // and Enter are the field's (see `which`), not the deck's.
        if self.edit.name_edit.is_some() {
            return false;
        }
        let Some((key, modifiers)) = typed(ui) else {
            return false;
        };
        // Esc has already taken the focus away: it is asked about where it was.
        let at = if key == Key::Escape {
            self.keyboard.focus
        } else {
            focused(ui)
        };
        let items = self.page_items(snap);
        let spot = self.spot_of(ui, at, &items);
        let board = self.board(ui, snap);
        // On the left the arrows go where this says and nowhere else; while
        // keys are recorded they are only keys.
        let ours = !matches!(spot, Spot::Column | Spot::Elsewhere) && !board.held;
        if is_arrow(key) && (ours && !board.typing || board.recording) {
            ui.ctx().memory_mut(|m| m.move_focus(FocusDirection::None));
        }
        if let Some(changed) = self.control_key(spot, key, modifiers, &items, snap, board.held) {
            return changed;
        }
        let act = keys::decide(spot, key, modifiers, &board, &self.keyboard.cells);
        self.act(ui, act, spot, snap, store, &items)
    }

    /// The keys of a control in its place: Enter gives them to it, the arrows and
    /// the Page and Home keys go to it while it has them, and Escape takes them back.
    /// Some(changed) when the key was the control's; None when it is the deck's.
    fn control_key(
        &mut self,
        spot: Spot,
        key: Key,
        modifiers: Modifiers,
        items: &[Item],
        snap: &Snapshot,
        covered: bool,
    ) -> Option<bool> {
        let Spot::Cell(index) = spot else {
            return None;
        };
        let item = items.get(index)?;
        deck_controls::control_of(item, snap)?;
        let id = deck::key_id(item);
        let plain = !modifiers.shift && !modifiers.alt && !modifiers.command && !modifiers.ctrl;
        match controls::key_route(covered, self.keyboard.turning == Some(id), key, plain) {
            KeyRoute::Take => {
                self.keyboard.turning = Some(id);
                Some(false)
            }
            KeyRoute::Give => {
                self.keyboard.turning = None;
                Some(false)
            }
            KeyRoute::Control => Some(false),
            KeyRoute::Deck => None,
        }
    }

    fn act(
        &mut self,
        ui: &mut Ui,
        act: Act,
        spot: Spot,
        snap: &Snapshot,
        store: &MacroStore,
        items: &[Item],
    ) -> bool {
        match act {
            Act::Nothing => return false,
            Act::Deck(index) => {
                if let Some(name) = self.order.get(index).cloned() {
                    focus(ui, tabs::tab_id(&name));
                    self.open_page(name);
                }
            }
            Act::Cell(index) => match items.get(index) {
                Some(item) => {
                    self.chosen = Some(item.clone());
                    super::way::reach::ask_if_due(ui.ctx());
                    focus(ui, deck::key_id(item));
                    self.keyboard.reveal = true;
                }
                None => {
                    focus(ui, add_id());
                    self.keyboard.reveal = true;
                }
            },
            Act::AllDecks => focus(ui, tabs::all_decks_id()),
            Act::NewDeck => focus(ui, tabs::new_deck_id()),
            Act::Undo => focus(ui, undo_id()),
            Act::Menu => sidebar::focus_entry(ui.ctx(), Section::Decks),
            Act::Back => self.keyboard.to_chosen = true,
            Act::IntoColumn => {
                match spot {
                    Spot::Cell(index) => self.chosen = items.get(index).cloned(),
                    _ => self.chosen = None,
                }
                self.edit.what_said = false;
                self.keyboard.focus_name = true;
                return false;
            }
            Act::Free(place) => {
                focus(ui, free_id(place));
                self.keyboard.reveal = true;
            }
            Act::Step(from, rows, across) => {
                let cells = &self.keyboard.cells;
                let Some(item) = items.get(from).filter(|_| from < cells.places.len()) else {
                    return false;
                };
                let after = stepped(&cells.sizes, &cells.places, from, rows, across);
                let Some(after) = after else {
                    return false;
                };
                if let Err(error) = self.write_places(store, items, &cells.sizes, &after) {
                    self.notice(format!("Could not save that. {error}"), snap.clock);
                }
                self.chosen = Some(item.clone());
                focus(ui, deck::key_id(item));
                self.keyboard.reveal = true;
            }
            Act::MoveDeck(from, to) => self.move_page(store, snap, from, to),
            Act::NewButton => {
                self.flush_before_leaving(store, snap);
                self.open_way(ui.ctx(), "");
            }
            Act::DeleteButton(index) => {
                self.chosen = items.get(index).cloned();
                self.delete_from_keyboard(store, snap);
            }
            Act::DeleteChosen if self.chosen.is_some() => self.delete_from_keyboard(store, snap),
            Act::DeleteChosen | Act::DeleteDeck => {
                if self.can_delete_deck(snap) {
                    self.delete_page(store, snap);
                    self.keyboard.to_chosen = true;
                }
            }
        }
        true
    }

    fn delete_from_keyboard(&mut self, store: &MacroStore, snap: &Snapshot) {
        self.flush_before_leaving(store, snap);
        self.delete_chosen(store, &Snapshot::after(snap, store));
        self.edit.forget_result();
        self.keyboard.to_chosen = true;
    }

    /// The widget of what is chosen: a button, or the open deck's tab.
    fn chosen_widget(&self) -> Option<Id> {
        match &self.chosen {
            Some(item) => Some(deck::key_id(item)),
            None => self.open.as_deref().map(tabs::tab_id),
        }
    }

    /// After the section is drawn: a button or tab that the keyboard reached on
    /// its own (Tab, the arrows of the column) is chosen, and a choice made
    /// elsewhere takes the keyboard along.
    pub(super) fn keyboard_settle(&mut self, ui: &Ui, snap: &Snapshot) {
        // A control that lost the keyboard gives its keys back.
        if self.keyboard.turning.is_some() && focused(ui) != self.keyboard.turning {
            self.keyboard.turning = None;
        }
        if std::mem::take(&mut self.keyboard.window_closing) {
            ui.ctx().request_repaint();
            return;
        }
        if let Some(id) = self.keyboard.give_back.take() {
            // A control that is not drawn any more cannot take the keyboard: the chosen button does.
            if ui.ctx().read_response(id).is_some() {
                focus(ui, id);
            } else {
                self.keyboard.to_chosen = true;
            }
            ui.ctx().request_repaint();
        }
        if std::mem::take(&mut self.keyboard.to_chosen)
            && let Some(id) = self.chosen_widget()
        {
            focus(ui, id);
            self.keyboard.reveal = true;
            ui.ctx().request_repaint();
        }
        let now = focused(ui);
        let items = self.page_items(snap);
        let on = now.and_then(|id| {
            if let Some(item) = items.iter().find(|item| deck::key_id(item) == id) {
                return Some(Some(item.clone()));
            }
            let tab = self.open.as_deref().map(tabs::tab_id);
            (tab == Some(id)).then_some(None)
        });
        if let Some(on) = on {
            if now != self.keyboard.focus {
                self.chosen = on;
            } else if self.chosen != on
                && let Some(id) = self.chosen_widget()
            {
                focus(ui, id);
                ui.ctx().request_repaint();
            }
        }
        self.keyboard.focus = focused(ui);
    }
}
