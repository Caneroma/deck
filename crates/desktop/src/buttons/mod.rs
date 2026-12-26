//! "Your Decks" in the PC window: the decks as tabs, the buttons of the open
//! deck, and the column on the right, which changes what is chosen on the left:
//! a button, or the deck. The stored buttons are read from the host's
//! `MacroStore` every frame, so a change made elsewhere (a phone, a hand edit)
//! shows at once. Only what is not stored (empty decks, the order of the decks
//! in the window) lives here. A new button is made in the way (`way`) and is
//! stored only when it is added.

mod actions;
mod choices;
pub(crate) mod controls;
mod deck;
mod deck_controls;
mod deck_media;
mod deck_panel;
mod deck_turn;
mod devices;
mod edit;
mod edit_fields;
mod edit_model;
mod edit_parts;
mod edit_save;
mod edit_script;
mod edit_size;
mod edit_switch;
mod edit_try;
mod files;
mod first;
mod flight;
mod grid;
mod keyboard;
pub(crate) mod keys;
mod levels;
pub mod model;
pub mod ops;
mod overlay;
mod pages;
pub(crate) mod places;
mod program_window;
mod programs;
mod show_once;
mod size_base;
mod switch_form;
mod tabs;
pub(crate) mod way;
mod way_flow;
mod widgets;
#[cfg(test)]
pub(crate) use edit_parts::look as edit_look_for_test;

use deck_host::macros::MacroKind;
use deck_host::macros::places::Place;
use deck_host::macros::{MacroDefinition, MacroStore};
use deck_protocol::MacroRunState;
use deck_protocol::{MacroRun, MacroState};
use eframe::egui::{Rect, Sense, Ui, UiBuilder, pos2, vec2};

use crate::device_model::now_unix_ms;
use crate::host::MacroHandles;
use crate::layout::{LayoutMode, layout_mode};
use crate::look::bar::{self, Step};
use crate::look::colors::{BLUE, TEXT};
use crate::look::fonts;
use crate::look::key::{self, Button};
use crate::section_head;
use tokio::runtime::Handle;

use model::{EmptyDeck, Item, RunOutcome};
use ops::Removed;

/// The column beside the deck: 360 wide, with 24 points between it and the deck.
const DRAWER_WIDTH: f32 = 336.0;
const COLUMN_GAP: f32 = 24.0;
/// How far the bar sits below the tray, and how tall it is.
const BAR_HEIGHT: f32 = 60.0;
const ROW_GAP: f32 = 12.0;
/// The row of tabs starts 86 points below the section's top while the line under
/// the title takes one line: the title row (48), the line and 14.
const TABS_TOP: f32 = 86.0;
/// The room the column takes beside the deck (the column and its gap).
pub const DRAWER_SPACE: f32 = DRAWER_WIDTH + COLUMN_GAP;

/// What the window read from the host this frame.
pub(crate) struct Snapshot {
    pub defs: Vec<MacroDefinition>,
    pub runs: Vec<MacroRun>,
    /// What is known of the buttons that show a state.
    pub states: Vec<MacroState>,
    /// Milliseconds since the Unix epoch, for the runs.
    pub now: u64,
    /// The window's own clock in seconds, for the message bar.
    pub clock: f64,
}

impl Snapshot {
    fn read(handles: &MacroHandles, clock: f64) -> Self {
        let catalog = handles.service.catalog();
        Self {
            defs: handles.store.list(),
            runs: catalog.runs,
            states: catalog.states,
            now: now_unix_ms(),
            clock,
        }
    }

    /// Each stored button's id and the page it is on, in stored order.
    pub fn stored_pairs(&self) -> Vec<(&str, &str)> {
        self.defs
            .iter()
            .map(|d| (d.id.as_str(), model::page_of_group(&d.group)))
            .collect()
    }

    /// The stored buttons other than `item`.
    pub(crate) fn defs_but(&self, item: &Item) -> Vec<MacroDefinition> {
        let Item::Stored(own) = item;
        self.defs.iter().filter(|d| d.id != *own).cloned().collect()
    }

    /// The same frame's reading, with the buttons as they are stored now.
    pub(crate) fn after(snap: &Snapshot, store: &MacroStore) -> Self {
        Self {
            defs: store.list(),
            runs: snap.runs.clone(),
            states: snap.states.clone(),
            now: snap.now,
            clock: snap.clock,
        }
    }

    pub fn groups(&self) -> Vec<&str> {
        self.defs.iter().map(|d| d.group.as_str()).collect()
    }

    pub fn definition(&self, id: &str) -> Option<&MacroDefinition> {
        self.defs.iter().find(|d| d.id == id)
    }

    /// The last run of button `id`, as the deck shows it.
    pub fn last_run(&self, id: &str) -> Option<RunOutcome> {
        let run = self
            .runs
            .iter()
            .filter(|run| run.macro_id == id)
            .max_by_key(|run| run.started_at_ms)?;
        if run.state == MacroRunState::Running as i32 {
            Some(RunOutcome::Running {
                started: run.started_at_ms,
            })
        } else if run.state == MacroRunState::Succeeded as i32 {
            Some(RunOutcome::Succeeded {
                finished: run.finished_at_ms,
            })
        } else if run.state == MacroRunState::Failed as i32 && !run.stopped {
            // What a person stopped did not go wrong.
            Some(RunOutcome::Failed)
        } else if run.state == MacroRunState::TimedOut as i32 {
            Some(RunOutcome::TimedOut)
        } else {
            None
        }
    }
}

/// A deleted thing and what Undo needs to put it back.
pub(crate) enum Undo {
    Button {
        removed: Box<Removed>,
        page: String,
        page_index: usize,
    },
    Page {
        page: String,
        index: usize,
        removed: Vec<Removed>,
        fresh: bool,
    },
    /// "Two buttons" added together: Undo takes both away, from the page they were added to.
    Added {
        ids: Vec<String>,
        page: String,
        names: String,
    },
}

/// A line of the message bar that only says something.
pub(crate) struct Message {
    pub text: String,
    pub shown_at: f64,
}

/// The section's state. Empty decks, new buttons and the choice live here; the
/// stored buttons are read from the host each frame.
#[derive(Default)]
pub struct ButtonsView {
    /// The decks in the window's order.
    pub(crate) order: Vec<String>,
    /// Decks without stored buttons: made by New deck, or emptied in the window.
    pub(crate) fresh: Vec<String>,
    /// The empty decks of the last start, until the stored buttons are read.
    returning: Option<Vec<EmptyDeck>>,
    /// The decks without a stored button, as last seen.
    empty: Option<Vec<EmptyDeck>>,
    pub(crate) open: Option<String>,
    /// The chosen button of the open deck; none: the deck itself is chosen.
    pub(crate) chosen: Option<Item>,
    pub(crate) drag: Option<deck::Drag>,
    pub(crate) landing: Option<deck::Landing>,
    pub(crate) tray_scroll: f32,
    /// The deck name being typed in the column.
    pub(crate) naming: Option<deck_panel::Naming>,
    /// Where the list of all decks hangs while it is open.
    pub(crate) all_decks: Option<Rect>,
    pub(crate) tabs: tabs::Tabs,
    pub(crate) keyboard: keyboard::Keyboard,
    /// The deck before the first press on a size of the chosen button; forgotten when
    /// another button or deck is chosen, and when the section is left.
    pub(crate) size_base: Option<size_base::Base>,
    /// The levels of the wheels, sliders and buttons of one of a few: read while the page is shown.
    pub(crate) levels: levels::Levels,
    /// The wheels of the open deck as they were drawn (their bodies), and the scroll the
    /// mouse wheel gave over one of them: a wheel turns, the deck does not scroll.
    pub(crate) wheels: Vec<(eframe::egui::Id, Rect)>,
    pub(crate) wheel_scroll: Option<(eframe::egui::Id, f32)>,
    /// Who the mouse wheel's scroll belongs to from frame to frame (see `take_wheel_scroll`).
    pub(crate) scroll_owner: controls::ScrollOwner,
    /// A question of the window is open: no key acts on the section.
    pub(crate) blocked: bool,
    /// The column of the chosen button: its form and what is pending.
    pub(crate) edit: edit::EditState,
    /// The window over the section, if one is open.
    pub(crate) window: Option<actions::Window>,
    /// The way of "New button", while it is open: the sheet over the content area.
    pub(crate) way: Option<way::Way>,
    /// The looks that "Show it once" reads, when a test feeds them by hand.
    pub(crate) test_looks: Option<show_once::Looks>,
    /// The programs of this PC, and the wait for its file window.
    pub(crate) programs: programs::Programs,
    pub(crate) devices: devices::Devices,
    pub(crate) files: files::Files,
    pub(crate) undo: Option<(Undo, f64)>,
    pub(crate) message: Option<Message>,
    /// The free place the way's new button was asked for on.
    pub(crate) new_place: Option<Place>,
    /// The buttons the way has added, which decide the tip under the title.
    pub(crate) made: u32,
    /// The button the last add made (the second one of Two buttons): the tray shows it until
    /// the person scrolls, presses in the tray or chooses another button (`reveal_from`).
    pub(crate) reveal_to: Option<Item>,
    /// The button chosen when the last add was made.
    pub(crate) reveal_from: Option<Item>,
    /// The button that "Add to my deck" made, on its way to its place in the deck.
    pub(crate) flight: Option<flight::Flight>,
    /// The sheet of that button, fading while it flies.
    pub(crate) leaving: Option<flight::Leaving>,
}

impl ButtonsView {
    /// Whether a key recorder waits for keys now: the way's page that records, or a chord
    /// field of the column. While one does, Ctrl with Plus, Minus, Equals and 0 are keys to record.
    pub(crate) fn recording_keys(&self) -> bool {
        self.way.as_ref().is_some_and(|way| way.keys.is_listening())
            || self.edit.recording
            || self.edit.recording_off
    }

    pub fn new() -> Self {
        Self::default()
    }

    /// Whether something is on the deck's keys or in its way: a sheet, a menu, a list,
    /// the large editor, a question, a drag. Then the deck is behind it and takes no key or turn.
    pub(crate) fn held(&self) -> bool {
        self.blocked
            || self.window.is_some()
            || self.way.is_some()
            || self.edit.menu.is_some()
            || self.edit.moving
            || self.edit.asking
            || self.all_decks.is_some()
            || self.tabs.dragging()
            || self.drag.as_ref().is_some_and(|drag| drag.lifted)
    }

    /// The host's level service, once the host runs. Each frame asks; the first answer is kept.
    pub(crate) fn attach_levels(
        &mut self,
        ctx: &eframe::egui::Context,
        service: Option<deck_host::levels::LevelService>,
    ) {
        self.levels.attach(service, ctx);
    }

    /// The buttons added before, as kept from the last start.
    pub(crate) fn restore_made(&mut self, made: u32) {
        self.made = made;
    }

    /// The buttons the way has added, as they are kept for the next start.
    pub(crate) fn made_count(&self) -> u32 {
        self.made
    }

    /// The decks without a button, as they were kept from the last start.
    pub(crate) fn restore_empty_decks(&mut self, mut decks: Vec<EmptyDeck>) {
        decks.sort_by_key(|deck| deck.place);
        self.returning = Some(decks);
    }

    /// The decks without a button now, to keep for the next start. None until
    /// the stored buttons have been read once.
    pub(crate) fn empty_decks(&self) -> Option<&[EmptyDeck]> {
        self.returning.is_none().then_some(self.empty.as_deref()?)
    }

    /// Notes which decks of the row have no stored button, and where they stand.
    fn note_empty_decks(&mut self, snap: &Snapshot) {
        let stored = model::stored_pages(&snap.groups());
        let empty = self
            .order
            .iter()
            .enumerate()
            .filter(|(_, page)| !stored.contains(page))
            .map(|(place, page)| EmptyDeck {
                name: page.clone(),
                place,
            })
            .collect();
        self.empty = Some(empty);
    }

    /// The section comes up: the open deck is chosen.
    pub(crate) fn opened(&mut self) {
        self.chosen = None;
        self.all_decks = None;
    }

    /// The section: the deck with its title and tabs, and beside it from the top
    /// the column that changes what is chosen. Narrow windows show the deck alone.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        handles: &MacroHandles,
        runtime: Option<&Handle>,
        title: &str,
        line: &str,
    ) {
        let clock = ui.input(|i| i.time);
        // Another button or deck chosen forgets the deck a size press started from.
        let same = self.size_base.as_ref().is_some_and(|base| {
            self.chosen == Some(Item::Stored(base.id.clone()))
                && self.open.as_deref() == Some(base.page.as_str())
        });
        if !same {
            self.size_base = None;
        }
        // The buttons are on the screen: their states are read while they are.
        handles.service.looked_at();
        self.levels.hold(true, runtime);
        self.levels.poll(clock);
        self.levels.repaint_soon();
        // What this PC offers is read in the background and kept; the way and the search use it.
        // Asked again only while the way is open: the way is what needs a kind that is not there yet.
        let offers = if self.way.is_some() {
            self.levels.offers_again()
        } else {
            self.levels.offers()
        };
        way::reach::set_offers(offers);
        // The outputs the sound server lists are asked (at most every two seconds) while the way is open,
        // and while the column shows one of a few (its "Which ones" needs them).
        let few_column = self.edit.item.is_some() && self.edit.form.kind == MacroKind::Few;
        let listed = (self.way.is_some() || few_column)
            .then(|| self.levels.outputs_listing())
            .flatten()
            .map(|outputs| deck_host::levels::few::offered(&outputs));
        way::reach::set_outputs(listed);
        let mut snap = Snapshot::read(handles, clock);
        let store = handles.store.as_ref();
        self.sync(&snap);
        self.keep_chosen(&snap);
        // A name typed for a deck that is no longer the chosen thing is stored.
        if self
            .naming
            .as_ref()
            .is_some_and(|n| self.chosen.is_some() || self.open.as_ref() != Some(&n.page))
        {
            self.commit_naming(store, &snap);
            snap = Snapshot::after(&snap, store);
        }
        if self.keyboard_keys(ui, &snap, store) {
            snap = Snapshot::after(&snap, store);
            self.sync(&snap);
            self.keep_chosen(&snap);
        }

        self.programs.poll();
        if let Some((purpose, path)) = self.files.answer() {
            if let Some(path) = path {
                self.file_chosen(ui.ctx(), store, &snap, purpose, path);
            }
            snap = Snapshot::after(&snap, store);
            self.sync(&snap);
        }
        match self.files.just_lost() {
            Some(files::Purpose::Way(kind)) => self.way_path_wanted(kind),
            Some(_) => self.path_field_wanted(),
            None => {}
        }

        let area = ui.available_rect_before_wrap();
        ui.allocate_rect(area, Sense::hover());
        // With no button at all the first page takes the whole area: no column.
        let first = self.first_time(&snap);
        let wide = !first && layout_mode(area.width()) == LayoutMode::Wide;
        let left_width = if wide {
            area.width() - DRAWER_SPACE
        } else {
            area.width()
        };
        let left = Rect::from_min_size(area.min, vec2(left_width, area.height()));
        let mut picked = None;
        ui.scope_builder(UiBuilder::new().max_rect(left), |ui| {
            if first {
                picked = self.first_page(ui, left, &snap, store);
            } else {
                self.deck_column(ui, &snap, store, title, line);
            }
        });
        if let Some(pick) = picked {
            self.first_pick(ui.ctx(), pick);
        }
        let right = wide
            .then(|| Rect::from_min_max(pos2(area.right() - DRAWER_WIDTH, area.top()), area.max));
        self.keyboard.column = right;
        match right {
            Some(right) => {
                // What the deck side just changed shows in the column at once.
                let snap = Snapshot::after(&snap, store);
                ui.scope_builder(UiBuilder::new().max_rect(right), |ui| {
                    self.edit_column(ui, &snap, handles, runtime);
                });
            }
            None => self.keyboard.focus_name = false,
        }
        // The list of a kind, a page, a device or a stop time: drawn once, over the column or the large editor.
        self.edit_menus(ui, &snap, handles.store.as_ref());
        let snap = Snapshot::after(&snap, store);
        self.show_window(ui.ctx(), handles, runtime, &snap, area);
        let snap = Snapshot::after(&snap, store);
        self.sync(&snap);
        self.keyboard_settle(ui, &snap);
        self.note_empty_decks(&snap);
    }

    /// Drops what belonged to a window that is gone: what is held or half done
    /// with the pointer or the keys, and what is timed by that window's clock.
    pub(crate) fn window_closed(&mut self) {
        self.levels.hold(false, None);
        // A control of a button not stored yet is no longer read once its window is gone.
        self.levels.preview(None);
        self.drag = None;
        self.landing = None;
        self.all_decks = None;
        self.window = None;
        self.files.stop();
        self.programs.window_closed();
        self.devices = devices::Devices::default();
        self.tabs = tabs::Tabs::default();
        self.keyboard = keyboard::Keyboard::default();
        self.chosen = None;
        self.undo = None;
        self.message = None;
        self.flight = None;
        self.leaving = None;
        self.edit.menu = None;
        self.edit.anchor = None;
        self.edit.saved_at = None;
        self.edit.dirty_at = None;
        self.edit.recording = false;
    }

    /// Stores what is still waiting, a button's change or a deck's typed name,
    /// when the section is left or the window closes.
    pub fn leave(&mut self, handles: &MacroHandles) {
        let store = handles.store.as_ref();
        self.size_base = None;
        self.levels.hold(false, None);
        // A control of a button not stored yet is no longer read once its window is gone.
        self.levels.preview(None);
        let snap = Snapshot::read(handles, 0.0);
        self.window = None;
        self.files.stop();
        self.flush_before_leaving(store, &snap);
        self.commit_naming(store, &Snapshot::after(&snap, store));
        if self.empty.is_some() {
            self.note_empty_decks(&Snapshot::after(&snap, store));
        }
    }

    /// The title and its line, the tabs, then the deck, then the bar that is showing, if any.
    fn deck_column(
        &mut self,
        ui: &mut Ui,
        snap: &Snapshot,
        store: &MacroStore,
        title: &str,
        line: &str,
    ) {
        let area = ui.max_rect();
        // A tip under the title for the first buttons made, then the line of the section.
        let tip = way::tips::tip_after(self.made);
        let (line, colour) = match tip {
            Some(tip) => (tip, section_head::TIP),
            None => (line, section_head::SOFT_LINE),
        };
        // A narrow deck wraps the line under the title, which pushes the tabs down.
        let font = fonts::text(section_head::LINE_SIZE);
        let one = ui
            .painter()
            .layout_no_wrap(line.to_owned(), font.clone(), TEXT)
            .size()
            .y;
        let all = ui
            .painter()
            .layout(line.to_owned(), font, TEXT, area.width())
            .size()
            .y;
        let wrapped = all - one;
        let head = Rect::from_min_size(area.min, vec2(area.width(), TABS_TOP + wrapped));
        ui.scope_builder(UiBuilder::new().max_rect(head), |ui| {
            section_head::section_head_in(ui, title, line, colour, |ui| self.head_buttons(ui));
        });
        let row = Rect::from_min_size(
            pos2(area.left(), area.top() + TABS_TOP + wrapped),
            vec2(area.width(), tabs::ROW_HEIGHT),
        );
        let ring = self.chosen.is_none() && !self.frame_is_elsewhere(ui);
        self.tab_row(ui, row, snap, store, ring);

        let mut tray = Rect::from_min_max(pos2(area.left(), row.bottom() + ROW_GAP), area.max);
        if self.bar_showing(ui) {
            let bar_rect = Rect::from_min_size(
                pos2(area.left(), area.bottom() - BAR_HEIGHT),
                vec2(area.width(), BAR_HEIGHT),
            );
            tray.max.y = bar_rect.top() - ROW_GAP;
            ui.scope_builder(UiBuilder::new().max_rect(bar_rect), |ui| {
                self.bar(ui, snap, store);
            });
        }
        // The tabs may have opened another deck or moved one in this very frame.
        self.tray(ui, tray, &Snapshot::after(snap, store), store);
    }

    /// New button, at the right of the title row.
    fn head_buttons(&mut self, ui: &mut Ui) {
        let new_button = Button {
            picture: Some("plus"),
            tint: BLUE,
            lit: true,
            ..Button::new(keyboard::new_button_id(), "New button")
        };
        if key::button(ui, &new_button).acted {
            self.open_way(ui.ctx(), "");
        }
    }

    pub(crate) fn bar_showing(&self, ui: &Ui) -> bool {
        let now = ui.input(|i| i.time);
        let undo = self
            .undo
            .as_ref()
            .is_some_and(|(_, at)| bar::showing(*at, now));
        let message = self
            .message
            .as_ref()
            .is_some_and(|m| bar::showing(m.shown_at, now));
        undo || message
    }

    /// The bar with Undo after a delete, or the one line that says a change failed.
    pub(crate) fn bar(&mut self, ui: &mut Ui, snap: &Snapshot, store: &MacroStore) {
        let width = ui.available_width();
        if let Some((undo, shown_at)) = &self.undo {
            let text = match undo {
                Undo::Button { removed, .. } => format!("{} deleted", removed.1.label),
                Undo::Page { page, .. } => format!("{page} deleted"),
                Undo::Added { names, .. } => format!("{names} added"),
            };
            let shown_at = *shown_at;
            match bar::bar(ui, keyboard::undo_bar_id(), &text, shown_at, width) {
                Step::Undo => {
                    self.apply_undo(store, snap);
                    self.keyboard.to_chosen = true;
                }
                Step::Gone => self.undo = None,
                Step::Shown => {}
            }
        } else if let Some(message) = &self.message
            && !bar::notice(ui, &message.text, message.shown_at, width)
        {
            self.message = None;
        }
    }

    /// Makes the window's pages match the stored buttons and the empty decks.
    fn sync(&mut self, snap: &Snapshot) {
        let stored = model::stored_pages(&snap.groups());
        let window_only = self.fresh.clone();
        self.fresh.retain(|page| !stored.contains(page));
        self.order = model::sync_pages(&self.order, &stored, &window_only);
        // Empty decks of the last start go back to their places, unless the
        // file has a deck of that name by now.
        for deck in self.returning.take().into_iter().flatten() {
            if !self.order.contains(&deck.name) {
                self.order
                    .insert(deck.place.min(self.order.len()), deck.name.clone());
                self.fresh.push(deck.name);
            }
        }
        if !self
            .open
            .as_ref()
            .is_some_and(|open| self.order.contains(open))
        {
            self.open = self.order.first().cloned();
        }
    }

    /// Chooses the deck when the chosen button is no longer one of its buttons.
    fn keep_chosen(&mut self, snap: &Snapshot) {
        if self
            .chosen
            .as_ref()
            .is_some_and(|chosen| !self.page_items(snap).contains(chosen))
        {
            self.chosen = None;
        }
    }

    /// The items of the open page, as the store and the new buttons put them.
    pub(crate) fn page_items(&self, snap: &Snapshot) -> Vec<Item> {
        match &self.open {
            Some(page) => model::page_items(&snap.stored_pairs(), page),
            None => Vec::new(),
        }
    }

    pub(crate) fn new_page(&mut self) {
        let name = model::new_page_name(&self.order);
        self.fresh.push(name.clone());
        self.order.push(name.clone());
        self.open_page(name);
        self.all_decks = None;
        // Its name stands in the column, chosen, ready to type over. A name still
        // being typed for another deck is stored by the field it was typed in.
        self.keyboard.focus_name = true;
    }

    /// Stores `items` as the order of the open page and remembers where the new buttons stand.
    pub(crate) fn commit(
        &mut self,
        store: &MacroStore,
        defs: &[MacroDefinition],
        items: &[Item],
    ) -> Result<(), String> {
        ops::write_page_order(store, defs, items)
    }

    /// Shows a line that a change could not be made, for a few seconds.
    pub(crate) fn notice(&mut self, text: String, now: f64) {
        self.message = Some(Message {
            text,
            shown_at: now,
        });
    }

    /// Deletes the chosen button (or new button) and offers Undo. Its neighbour
    /// is chosen, or the deck when it was the only one; the deck stays.
    pub(crate) fn delete_chosen(&mut self, store: &MacroStore, snap: &Snapshot) {
        let Some(item) = self.chosen.clone() else {
            return;
        };
        let now = snap.clock;
        let page = self.open.clone().unwrap_or_default();
        let page_index = self.order.iter().position(|p| *p == page).unwrap_or(0);
        // The button that takes the deleted one's place is chosen; past the end, the last one.
        let items = self.page_items(snap);
        let at = items.iter().position(|i| *i == item).unwrap_or(0);
        let remaining: Vec<Item> = items.iter().filter(|i| **i != item).cloned().collect();
        let next = remaining
            .get(at.min(remaining.len().saturating_sub(1)))
            .cloned();
        if remaining.is_empty() {
            self.keep_deck(&page);
        }
        match item {
            Item::Stored(id) => match ops::delete_button(store, &id) {
                Ok(removed) => {
                    self.undo = Some((
                        Undo::Button {
                            removed: Box::new(removed),
                            page,
                            page_index,
                        },
                        now,
                    ));
                    self.chosen = next;
                }
                Err(error) => self.notice(format!("Could not save that. {error}"), now),
            },
        }
    }

    /// Undo: puts the deleted button or page back where it stood.
    fn apply_undo(&mut self, store: &MacroStore, snap: &Snapshot) {
        let Some((undo, _)) = self.undo.take() else {
            return;
        };
        let result = match undo {
            Undo::Button {
                removed,
                page,
                page_index,
            } => {
                let removed_id = removed.1.id.clone();
                let result = ops::restore(store, vec![*removed]);
                if result.is_ok() {
                    self.place_page(&page, page_index);
                    self.open = Some(page.clone());
                    self.chosen = Some(Item::Stored(removed_id));
                }
                result.and_then(|()| self.settle_place(store, snap, &page))
            }
            Undo::Added { ids, page, .. } => {
                let mut result = Ok(());
                for id in &ids {
                    if let Err(error) = ops::delete_button(store, id) {
                        result = Err(error);
                        break;
                    }
                }
                if result.is_ok() {
                    self.open = Some(page.clone());
                    self.chosen = None;
                }
                result.and_then(|()| self.settle_place(store, snap, &page))
            }
            Undo::Page {
                page,
                index,
                removed,
                fresh,
            } => {
                let result = ops::restore(store, removed);
                if result.is_ok() {
                    self.place_page(&page, index);
                    if fresh {
                        self.fresh.push(page.clone());
                    }
                    self.open_page(page);
                }
                result
            }
        };
        if let Err(error) = result {
            self.notice(format!("Could not save that. {error}"), snap.clock);
        }
    }

    /// Puts `page` back into the window's order at `index`, unless it is there.
    fn place_page(&mut self, page: &str, index: usize) {
        if !self.order.iter().any(|p| p == page) {
            let at = index.min(self.order.len());
            self.order.insert(at, page.to_string());
        }
    }
}

#[cfg(test)]
mod deck_tests;
#[cfg(test)]
mod edit_tests;
#[cfg(test)]
mod grid_tests;
#[cfg(test)]
mod media_tests;
#[cfg(test)]
mod screen_tests;
#[cfg(test)]
mod size_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod way_tests;
