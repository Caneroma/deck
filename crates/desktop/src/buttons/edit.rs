//! The column of a chosen button (`column()`): a
//! card with what the button does and Try it with Change, the fields of its
//! choice that say what it does, its name, picture and colour, "If you want"
//! with the options of its kind, "More ways" for the settings of people who
//! know them, and at the foot "Move to ..." (from two decks on) and Delete.
//! There is no Save button: a change is stored a moment after the last key, and
//! at once when a choice is made or a field is left (`edit_save.rs`).

use deck_host::macros::MacroDefinition;
use deck_host::macros::MacroKind;
use deck_host::macros::MacroStore;
use deck_host::macros::script::Interpreter;
use deck_host::media::mute::Side;
use deck_protocol::MacroRunState;
use eframe::egui::{self, Event, Frame, Id, Key, Margin, Rect, ScrollArea, Ui, pos2, vec2};
use tokio::runtime::Handle;

use super::choices::{self, Choice};
use super::edit_fields::{self, Around, Command, Wish};
use super::edit_model::{self, Outcome};
use super::edit_parts::{self, place, row};
use super::edit_script;
use super::edit_switch;
use super::edit_try;
use super::model::{self, Item};
use super::switch_form::{self, ProgramFor};
use super::way::look_parts::{self, Scale};
use super::way::options;
use super::way::parts;
use super::way::results::PROVIDERS;
use super::way::sentence;
use super::way::sheet::{self, Say};
use super::widgets;
use super::{ButtonsView, Snapshot};
use crate::host::MacroHandles;
use crate::look::colors::{LINE, PANEL, SOFT, TRAY};
use crate::look::field;
use crate::look::fonts;
use crate::look::key::{self, Button, Width};
use crate::look::list;
use crate::look::seg::{self, Seg};
use crate::macros::colour::{SWATCHES, nearest_swatch};
use crate::macros::model::{MAX_LABEL_CHARS, MacroForm};
use crate::macros::picture::picture_for;

/// The panel's corners.
const CORNER: f32 = 18.0;
/// The body starts this far under the panel's top and stops this short of its
/// right side, so that its scroll bar stays inside the round corner.
const BODY_TOP: f32 = 10.0;
const BODY_RIGHT: f32 = 4.0;
/// The room around the column's parts inside the body: 18px at the
/// top and the sides (the body starts 10px under the panel's top).
const BODY_MARGIN: Margin = Margin {
    left: 18,
    right: 14,
    top: 8,
    bottom: 8,
};
/// Between two parts of the column: a label's 16px above it.
pub const GAP: f32 = 16.0;
/// From the card to the first label, when nothing is between: 18px.
const CARD_TO_LABELS: f32 = 18.0;
/// "If you want" has 20px above it.
const IF_YOU_WANT_ABOVE: f32 = 20.0;
pub const SIDE: f32 = 18.0;
/// How long "Saved" stays, and how long after the last key a change is stored.
pub const SAVED_SECS: f64 = 1.5;
pub const DEBOUNCE_SECS: f64 = 0.4;
/// The foot: a 1px line, the buttons at 11px from it, 12 points on.
const FOOT_HEIGHT: f32 = 71.0;
const FOOT_TOP: f32 = 11.0;
/// The room the question or the result takes under the card.
const RESULT_HEIGHT: f32 = 124.0;
const ASK_HEIGHT: f32 = 112.0;
const RESULT_GAP: f32 = 12.0;
/// The card: 15px corners, 16px across and 14px down.
const CARD_CORNER: f32 = 15.0;
const CARD_SIDE: f32 = 16.0;
const CARD_TOP: f32 = 14.0;
/// The sentence: 16px, on lines 1.45 times as high.
const CARD_SAY_SIZE: f32 = 16.0;
const CARD_SAY_LINE: f32 = 16.0 * 1.45;
/// The buttons come 12px under the sentence, and "Saved" 10px under them.
const CARD_BUTTONS_TOP: f32 = 12.0;
const CARD_SAVED_TOP: f32 = 10.0;
const SAVED_LINE: f32 = 17.0;
/// The line under the sentence of a program's mic that is not recording now.
const NOTE_TOP: f32 = 8.0;
const NOTE_LINE: f32 = 20.0;
const NOTE_SIZE: f32 = 15.0;
/// The pictures the column offers: four, and "More".
const COLUMN_PICTURES: usize = 4;
/// The name of "Start it with something", and its line.
const START_WITH_LINE: &str = "A file or a setting, if you know what this program takes.";
const START_WITH_FIELD: &str = "For example --fullscreen";
const START_WITH_HINT: &str = "A file, a folder or a website.";
const START_WITH_NAME: &str = "Start it with something";

/// What a control did this frame, so that the caller can store it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Touch {
    /// Text was typed: stored after the debounce.
    pub typed: bool,
    /// A choice was made: stored at once.
    pub now: bool,
    /// A field was left: a pending change is stored at once.
    pub left: bool,
}

/// A list that opens from a button in the column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Interpreter,
    Device,
    /// The ways a switch knows that it is on.
    Way,
}

/// The column's state: the button it shows, its form, and what is pending.
#[derive(Default)]
pub struct EditState {
    /// The button the form belongs to.
    pub item: Option<Item>,
    /// The name of a one of a few output being changed in its field. Reset with the form.
    pub name_edit: Option<super::way::few_pick::NameEdit>,
    /// What the button does, as it was chosen.
    pub choice: Choice,
    pub form: MacroForm,
    /// The stored definition the form was read from or last written as.
    pub loaded: Option<MacroDefinition>,
    /// The name before the name field was typed in: Esc and an empty name give it back.
    pub name_before: String,
    /// The person typed the name, so a website keeps it whatever its address is.
    pub name_typed: bool,
    /// The question of a button that asks first has just appeared.
    pub ask_fresh: bool,
    /// What had the keyboard when the column last scrolled to it.
    pub focus_seen: Option<Id>,
    /// "Start it with something" is switched on by the person, its field open.
    pub start_open: bool,
    /// What is being typed in "Start it with something" and in the path field.
    pub extra_text: Option<String>,
    pub path_text: Option<String>,
    /// When the last change was made, on the window's clock; `None` when nothing waits.
    pub dirty_at: Option<f64>,
    /// The soft line under the fields: what is missing, or why a save failed.
    pub note: Option<String>,
    /// When the last save succeeded, for "Saved".
    pub saved_at: Option<f64>,
    pub recording: bool,
    /// The keys of a switch's press for off are being recorded.
    pub recording_off: bool,
    pub what_said: bool,
    pub asking: bool,
    /// The run that Try it started, and the outcome when it could not start.
    pub run_id: Option<String>,
    pub refused: Option<Outcome>,
    /// The interpreters this PC has, read when a script is first shown.
    pub interpreters: Vec<(Interpreter, bool)>,
    pub menu: Option<Menu>,
    /// Where the open list is anchored.
    pub anchor: Option<Rect>,
    /// "Move to ..." is open: the foot shows the other decks and Cancel.
    pub moving: bool,
}

impl EditState {
    /// Reads `item` into the form: a stored button from the snapshot.
    pub fn load(&mut self, item: Option<Item>, snap: &Snapshot) {
        *self = Self {
            item: item.clone(),
            interpreters: std::mem::take(&mut self.interpreters),
            ..Self::default()
        };
        if let Some(Item::Stored(id)) = item
            && let Some(definition) = snap.definition(&id)
        {
            self.form = super::edit_save::form_of_stored(definition);
            self.choice = choices::of_form(&self.form);
            self.name_typed = !choices::named_by_app(&self.form);
            self.loaded = Some(definition.clone());
        }
        self.name_before = self.form.label.clone();
    }

    /// The form with the name it goes by: an emptied name field keeps the old
    /// name until something is typed.
    pub fn named_form(&self) -> MacroForm {
        let mut form = self.form.clone();
        if form.label.trim().is_empty() {
            form.label = self.name_before.clone();
        }
        form
    }

    /// Opens a list under the button at `anchor`.
    pub fn open_menu(&mut self, menu: Menu, anchor: Rect) {
        self.menu = Some(menu);
        self.anchor = Some(anchor);
    }

    /// True for a moment after a save, so that "Saved" shows.
    pub fn is_saved_recently(&self, now: f64) -> bool {
        self.saved_at.is_some_and(|at| now - at < SAVED_SECS)
    }

    /// Takes away what the last try showed (its result, its "What it said", its
    /// not-ready box) and the question that asked first: they describe the button as it was.
    pub fn forget_result(&mut self) {
        self.run_id = None;
        self.refused = None;
        self.what_said = false;
        self.asking = false;
    }
}

/// Whether "Start it with something" is on: the person switched it on, or the
/// program already has something to open with.
pub fn start_with_on(open: bool, stored: &str) -> bool {
    open || !stored.trim().is_empty()
}

/// The id of a deck in the "Move to ..." list.
pub fn move_id(page: &str) -> Id {
    Id::NULL.with(("buttons-edit-move", page))
}

/// The other decks a button can move to, in the window's order.
pub fn move_targets(order: &[String], here: &str) -> Vec<String> {
    order
        .iter()
        .filter(|page| page.as_str() != here)
        .cloned()
        .collect()
}

impl ButtonsView {
    /// Shows the column: the body, and the foot. A pending change is stored once
    /// the debounce is over.
    pub(crate) fn edit_column(
        &mut self,
        ui: &mut Ui,
        snap: &Snapshot,
        handles: &MacroHandles,
        runtime: Option<&Handle>,
    ) {
        let store = handles.store.as_ref();
        // Only a text field being typed in holds back a change from elsewhere: a focused button does not.
        self.edit_follow(store, snap, ui.ctx().text_edit_focused());
        let now = snap.clock;
        if let Some(dirty_at) = self.edit.dirty_at {
            if now - dirty_at >= DEBOUNCE_SECS {
                self.store_edit(store, snap);
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
        if self.edit.is_saved_recently(now) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }

        // With no button chosen the deck is, and the column is about it.
        if self.edit.item.is_none() {
            self.deck_column_panel(ui, snap, store);
            return;
        }
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, key::corners(CORNER), PANEL);
        edit_parts::look(ui);

        let line_y = rect.bottom() - FOOT_HEIGHT;
        let body = Rect::from_min_max(
            pos2(rect.left(), rect.top() + BODY_TOP),
            pos2(rect.right() - BODY_RIGHT, line_y),
        );
        self.edit_body(&mut place(ui, body), snap, handles, runtime);
        ui.painter()
            .hline(rect.x_range(), line_y + 0.5, egui::Stroke::new(1.0, LINE));
        let foot = Rect::from_min_max(
            pos2(rect.left() + SIDE, line_y),
            pos2(rect.right() - SIDE, rect.bottom()),
        );
        self.edit_foot(&mut place(ui, foot), snap, store);
    }

    /// Keeps the column on the chosen button. A change still waiting is stored
    /// before the column moves on, and a stored button changed elsewhere shows
    /// at once while nothing is being typed.
    /// `typing` is true while a field of the column has the focus: then a stored
    /// button changed elsewhere waits, so that what is typed is not replaced.
    pub(crate) fn edit_follow(&mut self, store: &MacroStore, snap: &Snapshot, typing: bool) {
        let chosen = self.chosen.clone();
        if self.edit.item != chosen {
            if self.edit.dirty_at.is_some() {
                self.store_edit(store, snap);
            }
            self.load_edit(chosen, snap);
            // A file window asked for the button before answers nobody.
            self.files.stop();
            return;
        }
        if !typing
            && self.edit.dirty_at.is_none()
            && let Some(Item::Stored(id)) = &chosen
            && let Some(current) = snap.definition(id)
            && self.edit.loaded.as_ref() != Some(current)
        {
            self.edit.form = super::edit_save::form_of_stored(current);
            self.edit.choice = choices::of_form(&self.edit.form);
            self.edit.name_typed = !choices::named_by_app(&self.edit.form);
            self.edit.loaded = Some(current.clone());
            self.edit.extra_text = None;
            self.edit.path_text = None;
        }
    }

    /// Reads `item` into the column.
    pub(crate) fn load_edit(&mut self, item: Option<Item>, snap: &Snapshot) {
        self.edit.load(item, snap);
    }

    /// The page the chosen button stands on, as the form says it.
    pub(crate) fn page_of_form(&self) -> String {
        model::page_of_group(&self.edit.form.group).to_string()
    }

    /// The card with what the button does, the question or the result of a try,
    /// the fields of its choice, the name, the picture and colour, "If you want",
    /// and "More ways". All of it scrolls above the foot. What it said replaces
    /// them while it is open.
    fn edit_body(
        &mut self,
        ui: &mut Ui,
        snap: &Snapshot,
        handles: &MacroHandles,
        runtime: Option<&Handle>,
    ) {
        let store = handles.store.as_ref();
        let saved = self.edit.is_saved_recently(snap.clock);
        ScrollArea::vertical()
            .id_salt("buttons-edit-body")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                Frame::NONE.inner_margin(BODY_MARGIN).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    if self.edit.what_said {
                        if edit_try::what_said(ui, &self.edit, snap) {
                            self.edit.what_said = false;
                        }
                        return;
                    }
                    self.size_row(ui, snap, store);
                    self.card(ui, snap, handles, runtime, saved);
                    if self.outcome(ui, snap, handles, runtime) {
                        ui.add_space(GAP);
                    } else {
                        ui.add_space(CARD_TO_LABELS);
                    }
                    let top = ui.cursor().top();
                    self.fields(ui, snap, store);
                    // A choice without fields leaves no second gap.
                    if ui.cursor().top() > top {
                        ui.add_space(GAP);
                    }
                    // A tile that only shows has a name only as an AI limits tile does; so has the timer tile.
                    let media = matches!(
                        self.edit.form.kind,
                        MacroKind::Music | MacroKind::Limits | MacroKind::Timer
                    );
                    if self.edit.form.kind != MacroKind::Music {
                        let touch = self.name_field(ui);
                        self.apply_touch(store, snap, touch);
                    }
                    if !media {
                        ui.add_space(GAP);
                        let touch = self.picture_and_colour(ui, store, snap);
                        self.apply_touch(store, snap, touch);
                        let touch = self.if_you_want(ui, store, snap);
                        self.apply_touch(store, snap, touch);
                        self.more_ways(ui, snap, store);
                    }
                });
                self.scroll_to_keyboard(ui);
            });
    }

    /// The card: the sentence of what the button does, with Try it (or Stop while
    /// its script runs) and Change, and "Saved" for a moment after a save.
    fn card(
        &mut self,
        ui: &mut Ui,
        snap: &Snapshot,
        handles: &MacroHandles,
        runtime: Option<&Handle>,
        saved: bool,
    ) {
        let say = Say {
            size: CARD_SAY_SIZE,
            line: CARD_SAY_LINE,
            centred: false,
            paint: true,
        };
        let pieces = sentence::sentence(
            &self.edit.form,
            self.edit.choice,
            self.programs.list(),
            None,
        );
        let inner_width = ui.available_width() - 2.0 * CARD_SIDE;
        let lines = sheet::say_height_lines(ui.painter(), inner_width, &pieces, &say);
        let say_height = lines as f32 * say.line;
        // A program's mic that is not recording says so under the sentence, in its own line.
        let mic = self
            .edit
            .form
            .of
            .as_ref()
            .and_then(|of| handles.service.program_mic_now(of));
        let note = edit_model::mic_note(self.edit.form.of.as_ref(), mic, self.programs.list());
        // A button for one program says it may not work in every program, under the sentence.
        let experimental = options::is_for_one_program(self.edit.choice, &self.edit.form)
            .then(|| parts::experimental_galley(ui.painter(), inner_width, NOTE_SIZE));
        let note_height = if note.is_some() {
            NOTE_TOP + NOTE_LINE
        } else if let Some(galley) = &experimental {
            NOTE_TOP + galley.size().y
        } else {
            0.0
        };
        // Under the buttons the card keeps 10px, the room of an empty line for
        // "worked": a save puts "Saved" in that room, and the card grows by its line.
        // A tile that only shows has no buttons under its sentence.
        let media = matches!(
            self.edit.form.kind,
            MacroKind::Music | MacroKind::Limits | MacroKind::Timer
        );
        let buttons_height = if media {
            0.0
        } else {
            CARD_BUTTONS_TOP + widgets::BUTTON_HEIGHT
        };
        let under_buttons = CARD_SAVED_TOP + if saved { SAVED_LINE } else { 0.0 };
        let height =
            CARD_TOP + say_height + note_height + buttons_height + under_buttons + CARD_TOP;
        let at = row(ui, height);
        ui.painter()
            .rect_filled(at, key::corners(CARD_CORNER), TRAY);
        let inner = Rect::from_min_max(
            pos2(at.left() + CARD_SIDE, at.top() + CARD_TOP),
            pos2(at.right() - CARD_SIDE, at.bottom() - CARD_TOP),
        );
        let words = sentence::plain(&pieces);
        sheet::say_block(
            ui.painter(),
            pos2(inner.left(), inner.top()),
            inner_width,
            &pieces,
            &say,
        );
        let said = Rect::from_min_size(inner.min, vec2(inner_width, say_height));
        ui.interact(
            said,
            Id::NULL.with("buttons-edit-said"),
            egui::Sense::hover(),
        )
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, words.clone()));
        if let Some(note) = note {
            let painter = ui.painter().clone();
            let words = painter.layout(note, fonts::text(NOTE_SIZE), SOFT, inner_width);
            painter.galley(
                pos2(inner.left(), inner.top() + say_height + NOTE_TOP),
                words,
                SOFT,
            );
        }
        if let Some(galley) = experimental {
            ui.painter().galley(
                pos2(inner.left(), inner.top() + say_height + NOTE_TOP),
                galley,
                SOFT,
            );
        }

        let buttons = Rect::from_min_size(
            pos2(
                inner.left(),
                inner.top() + say_height + note_height + CARD_BUTTONS_TOP,
            ),
            vec2(inner_width, widgets::BUTTON_HEIGHT),
        );
        let running = self.running_script(handles, snap);
        // A wheel, a slider, one of a few or a tile that only shows is not pressed, so it has no Try it.
        let control = matches!(self.edit.form.kind, MacroKind::Level | MacroKind::Few) || media;
        let mut child = place(ui, buttons);
        child.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            if !control {
                match edit_try::try_stop(ui, running.is_some()) {
                    edit_try::Foot::Try => self.try_edit(handles, snap, runtime),
                    edit_try::Foot::Stop => {
                        if let Some((id, run_id)) = running {
                            // The result box says how this run ends, whoever started it.
                            self.edit.run_id = Some(run_id);
                            self.edit.refused = None;
                            self.edit.asking = false;
                            let _ = handles.service.stop(&id);
                        }
                    }
                    _ => {}
                }
            }
            // A tile that only shows is changed by its own rows, not on a way: no Change.
            if !media {
                let change = Button {
                    picture: Some("pencil-simple"),
                    words: Some("Change"),
                    width: Width::Fit,
                    ..Button::new(Id::NULL.with("buttons-edit-change"), "Change")
                };
                if key::button(ui, &change).acted && self.edit.item.is_some() {
                    self.open_way_change(ui.ctx(), handles.store.as_ref(), snap);
                }
            }
        });
        if saved {
            ui.painter().text(
                pos2(inner.left(), buttons.bottom() + CARD_SAVED_TOP),
                egui::Align2::LEFT_TOP,
                "Saved",
                fonts::text(13.0),
                SOFT,
            );
        }
    }

    /// The question a button that asks first shows, or the result of the last
    /// try, under the card. Nothing when neither is there.
    fn outcome(
        &mut self,
        ui: &mut Ui,
        snap: &Snapshot,
        handles: &MacroHandles,
        runtime: Option<&Handle>,
    ) -> bool {
        if self.edit.asking {
            ui.add_space(RESULT_GAP);
            let at = row(ui, ASK_HEIGHT);
            let fresh = std::mem::take(&mut self.edit.ask_fresh);
            let name = self.edit.form.label.clone();
            match edit_try::ask(&mut place(ui, at), at, &name, fresh) {
                edit_try::Asked::Yes => {
                    self.edit.asking = false;
                    self.run_edit(handles, runtime);
                }
                edit_try::Asked::No => {
                    self.edit.asking = false;
                    ui.ctx()
                        .memory_mut(|memory| memory.request_focus(edit_try::try_id()));
                }
                edit_try::Asked::Nothing => {}
            }
            true
        } else if let Some(outcome) = self.current_outcome(snap) {
            ui.add_space(RESULT_GAP);
            let at = row(ui, RESULT_HEIGHT);
            // A program's words go nowhere the app can read them, and a mute says nothing.
            let silent = self.is_program()
                || matches!(
                    self.edit.choice,
                    Choice::Mic | Choice::Sound | Choice::Lock | Choice::Sleep
                );
            let can_say = !silent && self.edit.refused.is_none() && self.edit.run_id.is_some();
            let mic = self
                .edit
                .form
                .of
                .as_ref()
                .and_then(|of| handles.service.program_mic_now(of));
            let next = edit_model::next_call_line(&outcome, mic);
            if edit_try::result(&mut place(ui, at), at, &outcome, can_say, next) {
                self.edit.what_said = true;
            }
            true
        } else {
            false
        }
    }

    /// The fields of the choice, and what they ask for.
    /// "Program": which provider's limits an AI limits tile shows, one of three.
    fn provider_row(&mut self, ui: &mut Ui, snap: &Snapshot, store: &MacroStore) {
        edit_parts::label(ui, "Program");
        let current = PROVIDERS
            .iter()
            .position(|(id, ..)| Some(*id) == self.edit.form.limits.as_deref())
            .unwrap_or(0);
        let names: Vec<&str> = PROVIDERS.iter().map(|(_, name, ..)| *name).collect();
        let at = row(ui, seg::SMALL_HEIGHT);
        let picked = seg::seg_small(
            &mut place(ui, at),
            &Seg {
                id: Id::NULL.with("buttons-edit-limits"),
                items: &names,
                chosen: current,
                enabled: true,
                width: at.width(),
                // Each name keeps 10 points at each side: the three words are not near the edges.
                beside: 10.0,
            },
        );
        if let Some(index) = picked
            && index != current
        {
            self.edit.form.limits = Some(PROVIDERS[index].0.to_string());
            self.apply_touch(
                store,
                snap,
                Touch {
                    typed: false,
                    now: true,
                    left: false,
                },
            );
        }
    }

    fn fields(&mut self, ui: &mut Ui, snap: &Snapshot, store: &MacroStore) {
        // "Show it once" watches the programs of this list: it is read before
        // anybody asks for that.
        if matches!(
            self.edit.choice,
            Choice::Keys | Choice::Script | Choice::Program
        ) {
            self.programs.refresh_once(ui.ctx());
        }
        let mut around = Around {
            programs: &mut self.programs,
            devices: &mut self.devices,
            take_keyboard: &mut self.keyboard.focus_name,
        };
        let (touch, wish) = edit_fields::show(ui, &mut self.edit, &mut around);
        self.apply_touch(store, snap, touch);
        if self.edit.form.kind == MacroKind::Limits {
            self.provider_row(ui, snap, store);
        }
        let Some(item) = self.edit.item.clone() else {
            return;
        };
        if let Some(wish) = wish {
            self.ask(ui.ctx(), item, wish);
        }
    }

    /// What a field asks for: a program list for one part of a button, or the
    /// PC's file window.
    fn ask(&mut self, ctx: &eframe::egui::Context, item: Item, wish: Wish) {
        match wish {
            Wish::ChooseSwitchWay => self.open_programs(ctx, item, "", ProgramFor::Way),
            Wish::ChooseSwitchOff => self.open_programs(ctx, item, "", ProgramFor::Off),
        }
    }

    /// Scrolls the column to the part that has the keyboard, when it moves to
    /// one that is out of view.
    fn scroll_to_keyboard(&mut self, ui: &mut Ui) {
        let focused = ui.ctx().memory(|m| m.focused());
        if focused == self.edit.focus_seen {
            return;
        }
        self.edit.focus_seen = focused;
        let across = ui.max_rect().x_range();
        if let Some(part) = focused.and_then(|id| ui.ctx().read_response(id))
            && part.layer_id == ui.layer_id()
            && across.contains(part.rect.center().x)
            && !part.interact_rect.expand(0.5).contains_rect(part.rect)
        {
            ui.scroll_to_rect(part.rect.expand(8.0), None);
        }
    }

    /// The name field. Esc and an emptied field give the old name back.
    fn name_field(&mut self, ui: &mut Ui) -> Touch {
        edit_parts::label(ui, "Name");
        let id = Id::NULL.with("buttons-edit-name");
        let wanted = self.keyboard.focus_name;
        let at = row(ui, look_parts::NAME_HEIGHT);
        let mut side = place(ui, at);
        let (response, _) =
            look_parts::name_box(&mut side, id, &mut self.edit.form.label, MAX_LABEL_CHARS);
        if wanted {
            let chars = self.edit.form.label.chars().count();
            self.keyboard.focus_field(&side, &response, chars);
        }
        let mut touch = Touch {
            typed: response.changed(),
            left: response.lost_focus(),
            now: false,
        };
        if touch.typed {
            self.edit.name_typed = true;
        }
        // Leaving with Esc, or with nothing in the field, gives the old name back.
        if response.lost_focus()
            && (side.input(|i| i.key_pressed(Key::Escape))
                || self.edit.form.label.trim().is_empty())
            && self.edit.form.label != self.edit.name_before
        {
            self.edit.form.label = self.edit.name_before.clone();
            touch.now = true;
        }
        if !response.has_focus() {
            self.edit.name_before = self.edit.form.label.clone();
        }
        touch
    }

    /// The picture row, which offers four and "More", and the seven colours.
    fn picture_and_colour(&mut self, ui: &mut Ui, store: &MacroStore, snap: &Snapshot) -> Touch {
        let mut touch = Touch::default();
        edit_parts::label(ui, "Picture");
        let now = picture_for(&self.edit.form.icon, self.edit.form.site_icon.is_some());
        let row = look_parts::picture_row(
            ui,
            &look_parts::Pictures {
                now,
                first: now,
                choice: self.edit.choice,
                colour: &self.edit.form.colour,
                count: COLUMN_PICTURES,
                more: "More",
            },
            Scale::Column,
        );
        if let Some(name) = row.picked {
            self.edit.form.icon = format!(":{name}");
            touch.now = true;
        }
        if row.all {
            self.open_way_pictures(ui.ctx(), store, snap);
        }
        ui.add_space(GAP);
        edit_parts::label(ui, "Color");
        if let Some(index) = look_parts::colour_row(ui, &self.edit.form.colour, Scale::Column) {
            let hex = SWATCHES[index];
            if nearest_swatch(&self.edit.form.colour) != hex {
                self.edit.form.colour = hex.to_string();
                touch.now = true;
            }
        }
        touch
    }

    /// "If you want": the options of the kind, as sentences that say what happens.
    fn if_you_want(&mut self, ui: &mut Ui, store: &MacroStore, snap: &Snapshot) -> Touch {
        // A kind with no options (a wheel of keys) shows no heading for them.
        let wishes =
            options::wishes_of_at(self.edit.choice, &self.edit.form, super::way::reach::now());
        if wishes.is_empty() {
            return Touch::default();
        }
        ui.add_space(IF_YOU_WANT_ABOVE);
        edit_parts::label(ui, "If you want");
        let owner = self.edit.form.id.clone();
        let edited = options::show(
            ui,
            self.edit.choice,
            &mut self.edit.form,
            "column",
            &mut self.programs,
            &owner,
            &mut self.edit.name_edit,
        );
        if let Some(go) = edited.go {
            self.open_way_option(ui.ctx(), store, snap, go);
        }
        Touch {
            typed: edited.typed,
            now: edited.now,
            left: false,
        }
    }

    /// "More ways": the settings for people who know them. Only the buttons that
    /// have any show it: a program's start, a mic or speakers, a script's
    /// language, and for one that shows on and off the way it knows it and
    /// another press for off.
    fn more_ways(&mut self, ui: &mut Ui, snap: &Snapshot, store: &MacroStore) {
        let choice = self.edit.choice;
        let shows = matches!(choice, Choice::Program | Choice::Keys | Choice::Script)
            && self.edit.form.switch.is_some();
        if !shows
            && !matches!(
                choice,
                Choice::Program | Choice::Mic | Choice::Sound | Choice::Script
            )
        {
            return;
        }
        ui.add_space(GAP);
        edit_parts::label(ui, "More ways");
        let mut touch = Touch::default();
        let mut wish = None;
        match choice {
            Choice::Program => touch = self.start_with(ui),
            Choice::Mic | Choice::Sound => {
                let side = if choice == Choice::Sound {
                    Side::Sound
                } else {
                    Side::Mic
                };
                let words = if choice == Choice::Sound {
                    "Which speakers"
                } else {
                    "Which mic"
                };
                let mut around = Around {
                    programs: &mut self.programs,
                    devices: &mut self.devices,
                    take_keyboard: &mut self.keyboard.focus_name,
                };
                edit_fields::device(ui, &mut self.edit, &mut around, words, side);
            }
            Choice::Script => touch = edit_script::more(ui, &mut self.edit),
            _ => {}
        }
        if shows {
            ui.add_space(GAP);
            let mut around = Around {
                programs: &mut self.programs,
                devices: &mut self.devices,
                take_keyboard: &mut self.keyboard.focus_name,
            };
            let (by_hand, asked_way) = edit_switch::by_hand(ui, &mut self.edit, &mut around);
            touch = edit_switch::merge(touch, by_hand);
            wish = asked_way;
            // A script's other press is its option; one that was stored as keys or
            // a program stays editable here.
            if choice != Choice::Script
                || switch_form::off_index(&self.edit.form).is_some_and(|kind| kind != 2)
            {
                ui.add_space(GAP);
                let (off, asked) = edit_switch::more(ui, &mut self.edit, &self.programs);
                touch = edit_switch::merge(touch, off);
                wish = asked.or(wish);
            }
        }
        self.apply_touch(store, snap, touch);
        if let (Some(wish), Some(item)) = (wish, self.edit.item.clone()) {
            self.ask(ui.ctx(), item, wish);
        }
    }

    /// "Start it with something": a program's extra arguments, under a switch
    /// that says whether there are any. Switched off, they are taken away.
    fn start_with(&mut self, ui: &mut Ui) -> Touch {
        let command = Command::of(&self.edit.form.program, &self.programs);
        let stored = choices::shown_extra(command.extra());
        let mut on = start_with_on(self.edit.start_open, &stored);
        let mut text = self.edit.extra_text.clone().unwrap_or(stored.clone());
        let mut touch = Touch::default();
        let mut broken = false;
        let id = Id::NULL.with("buttons-edit-start-with");
        let mut typed = false;
        options::switch_box(
            ui,
            id,
            START_WITH_NAME,
            START_WITH_LINE,
            &mut on,
            &mut |ui: &mut Ui| {
                let at = row(ui, field::FIELD_HEIGHT);
                let response = field::field_on_sheet(
                    &mut place(ui, at),
                    Id::NULL.with("buttons-edit-extra"),
                    &mut text,
                    START_WITH_FIELD,
                    "Start it with",
                    at.width(),
                );
                typed = response.changed();
                touch.left |= response.lost_focus();
                edit_fields::hint(ui, START_WITH_HINT);
            },
        );
        if on != start_with_on(self.edit.start_open, &stored) {
            self.edit.start_open = on;
            if !on {
                // Switched off: what it would open with is taken away.
                self.edit.extra_text = None;
                if !stored.is_empty() && !command.command.is_empty() {
                    self.edit.form.program = command.with_extra(&[]);
                }
                touch.now = true;
            }
        }
        if typed {
            match choices::typed_extra(&text) {
                Ok(extra) if !command.command.is_empty() => {
                    self.edit.form.program = command.with_extra(&extra);
                }
                Ok(_) => {}
                Err(_) => broken = true,
            }
            self.edit.extra_text = Some(text);
            touch.typed = !broken;
        }
        if broken {
            edit_parts::note(ui, "A quote is not closed.", SOFT);
        }
        touch
    }

    /// Acts on what a control reported: a pending change waits for the debounce,
    /// a choice is stored at once, and a field that was left stores its change.
    pub(crate) fn apply_touch(&mut self, store: &MacroStore, snap: &Snapshot, touch: Touch) {
        if touch.typed {
            self.edit.dirty_at = Some(snap.clock);
            self.edit.note = None;
        }
        if touch.typed || touch.now {
            self.edit.forget_result();
        }
        if touch.now || (touch.left && self.edit.dirty_at.is_some()) {
            self.store_edit(store, snap);
        }
    }

    /// The foot: "Move to ..." (from two decks on) and Delete. While the decks
    /// are listed, the other decks and Cancel stand here. Esc closes the list,
    /// and the keyboard goes back to "Move to ...".
    fn edit_foot(&mut self, ui: &mut Ui, snap: &Snapshot, store: &MacroStore) {
        let area = ui.max_rect();
        let buttons = Rect::from_min_size(
            pos2(area.left(), area.top() + FOOT_TOP),
            vec2(area.width(), widgets::BUTTON_HEIGHT),
        );
        let here = self.page_of_form();
        let targets = move_targets(&self.order, &here);
        if self.edit.moving && ui.input(|i| i.key_pressed(Key::Escape)) {
            self.edit.moving = false;
            ui.ctx()
                .memory_mut(|m| m.request_focus(Id::NULL.with("buttons-edit-move")));
        }
        let mut child = place(ui, buttons);
        child.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if self.edit.moving {
                for page in &targets {
                    let button = Button {
                        width: Width::Fit,
                        ..Button::new(move_id(page), page)
                    };
                    if key::button(ui, &button).acted {
                        self.edit.moving = false;
                        self.move_edit_to_page(store, snap, page);
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let cancel = Button {
                        width: Width::Fit,
                        ..Button::new(Id::NULL.with("buttons-edit-move-cancel"), "Cancel")
                    };
                    if key::button(ui, &cancel).acted {
                        self.edit.moving = false;
                    }
                });
                return;
            }
            if !targets.is_empty() {
                let move_to = Button {
                    width: Width::Fit,
                    ..Button::new(Id::NULL.with("buttons-edit-move"), "Move to ...")
                };
                if key::button(ui, &move_to).acted {
                    self.edit.moving = true;
                    // The first deck of the list has the keyboard, so that Enter moves to it.
                    if let Some(first) = targets.first() {
                        ui.ctx().memory_mut(|m| m.request_focus(move_id(first)));
                    }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let delete = Button {
                    picture: Some("trash"),
                    width: Width::Fit,
                    ..Button::new(Id::NULL.with("buttons-edit-delete"), "Delete")
                };
                if key::button(ui, &delete).acted {
                    self.flush_before_leaving(store, snap);
                    self.delete_chosen(store, snap);
                    self.edit.run_id = None;
                    self.edit.refused = None;
                    self.edit.asking = false;
                }
            });
        });
    }

    /// The chosen button and its run, while that run is a script a person can
    /// stop, whoever started it.
    fn running_script(&self, handles: &MacroHandles, snap: &Snapshot) -> Option<(String, String)> {
        let Some(Item::Stored(id)) = &self.edit.item else {
            return None;
        };
        if !handles.service.stoppable(id) {
            return None;
        }
        let run = snap
            .runs
            .iter()
            .find(|run| run.macro_id == *id && run.state == MacroRunState::Running as i32)?;
        Some((id.clone(), run.run_id.clone()))
    }

    /// Writes the change still waiting for the debounce, if there is one.
    pub(crate) fn flush_before_leaving(&mut self, store: &MacroStore, snap: &Snapshot) {
        if self.edit.dirty_at.is_some() {
            self.store_edit(store, snap);
        }
    }

    /// The list that opens from the kind or the device button. It is drawn once a
    /// frame, over the column or over the large editor alike.
    pub(super) fn edit_menus(&mut self, ui: &mut Ui, snap: &Snapshot, store: &MacroStore) {
        let (Some(menu), Some(anchor)) = (self.edit.menu, self.edit.anchor) else {
            return;
        };
        let opener = Id::NULL.with(match menu {
            Menu::Device => "buttons-edit-device",
            Menu::Interpreter => "buttons-edit-kind",
            Menu::Way => "buttons-edit-way",
        });
        match menu {
            Menu::Device => {
                let side = match self.edit.choice {
                    Choice::Sound => Side::Sound,
                    _ => Side::Mic,
                };
                let devices = self.devices.of(ui.ctx(), side).to_vec();
                let chosen = self.edit.form.device.clone();
                let own = std::iter::once((None, edit_fields::OWN_DEVICE));
                let named = devices
                    .iter()
                    .map(|device| (Some(device.name.as_str()), device.label.as_str()));
                let (names, entries): (Vec<Option<&str>>, Vec<list::Entry>) = own
                    .chain(named)
                    .map(|(name, words)| {
                        let entry = list::Entry {
                            picture: None,
                            name: words,
                            note: None,
                            chosen: chosen.as_deref() == name,
                            enabled: true,
                        };
                        (name, entry)
                    })
                    .unzip();
                match list::list(
                    ui,
                    Id::NULL.with("buttons-edit-devices"),
                    anchor,
                    &entries,
                    true,
                    list::Columns::One,
                ) {
                    Some(list::Event::Picked(index)) => {
                        self.edit.menu = None;
                        self.edit.form.device = names[index].map(str::to_string);
                        self.edit.forget_result();
                        self.store_edit(store, snap);
                    }
                    Some(list::Event::Closed) => self.edit.menu = None,
                    None => {}
                }
            }
            Menu::Way => {
                let chosen = switch_form::way_index(&self.edit.form);
                let entries: Vec<list::Entry> = switch_form::WAYS
                    .iter()
                    .enumerate()
                    .map(|(index, name)| list::Entry {
                        picture: None,
                        name,
                        note: None,
                        chosen: chosen == Some(index),
                        enabled: true,
                    })
                    .collect();
                match list::list(
                    ui,
                    Id::NULL.with("buttons-edit-ways"),
                    anchor,
                    &entries,
                    true,
                    list::Columns::One,
                ) {
                    Some(list::Event::Picked(index)) => {
                        self.edit.menu = None;
                        switch_form::set_way(&mut self.edit.form, index);
                        self.edit.forget_result();
                        self.store_edit(store, snap);
                    }
                    Some(list::Event::Closed) => self.edit.menu = None,
                    None => {}
                }
            }
            Menu::Interpreter => {
                let effective = edit_script::effective(&self.edit.form);
                let names: Vec<&str> = self
                    .edit
                    .interpreters
                    .iter()
                    .map(|(interpreter, _)| edit_model::interpreter_name(*interpreter))
                    .collect();
                let entries: Vec<list::Entry> = self
                    .edit
                    .interpreters
                    .iter()
                    .zip(&names)
                    .map(|((interpreter, found), name)| list::Entry {
                        picture: None,
                        name,
                        note: (!found).then_some("Not on this PC"),
                        chosen: *interpreter == effective,
                        enabled: *found,
                    })
                    .collect();
                match list::list(
                    ui,
                    Id::NULL.with("buttons-edit-interpreters"),
                    anchor,
                    &entries,
                    true,
                    list::Columns::One,
                ) {
                    Some(list::Event::Picked(index)) => {
                        self.edit.menu = None;
                        let picked = self.edit.interpreters[index].0;
                        self.edit.form.interpreter = Some(picked);
                        self.store_edit(store, snap);
                    }
                    Some(list::Event::Closed) => self.edit.menu = None,
                    None => {}
                }
            }
        }
        // A closed list keeps no anchor.
        if self.edit.menu.is_none() {
            self.edit.anchor = None;
        }
        // After a pick, Esc, Tab or a press beside it the keyboard is back on the button the list came from.
        if self.edit.menu.is_none() {
            ui.ctx().memory_mut(|m| m.request_focus(opener));
        }
    }
}

/// The Escape key was pressed in this frame's input.
pub fn escape_pressed(events: &[Event]) -> bool {
    events.iter().any(|event| {
        matches!(
            event,
            Event::Key {
                key: Key::Escape,
                pressed: true,
                ..
            }
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_shows_for_one_and_a_half_seconds() {
        let state = EditState {
            saved_at: Some(10.0),
            ..EditState::default()
        };
        assert!(state.is_saved_recently(11.4));
        assert!(!state.is_saved_recently(11.5));
        assert!(!EditState::default().is_saved_recently(1.0));
    }

    #[test]
    fn escape_is_the_key_that_cancels_a_recording() {
        let escape = Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: eframe::egui::Modifiers::NONE,
        };
        assert!(escape_pressed(&[escape]));
        assert!(!escape_pressed(&[Event::Copy]));
    }
}
