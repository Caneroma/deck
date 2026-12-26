//! "New button" in the section: the way (`way`) opens over the content area, and
//! what it takes is made here. Nothing is stored until "Add to my deck". A result
//! is made into the button in the way, or leads to a page of the way. "Find it
//! yourself" starts the PC's file window; where there is none, or it is refused,
//! the path is written on a page of the way.

use std::time::Duration;

use deck_host::macros::MacroStore;
use deck_host::macros::registry::MacroKind;
use eframe::egui::{Context, Id, Rect};
use tokio::runtime::Handle;

use super::Undo;
use super::choices::Choice;
use super::edit::Touch;
use super::edit_model::{self, Outcome, outcome_of};
use super::edit_save;
use super::edit_try::refused_outcome;
use super::files::Purpose;
use super::model::{self, Item};
use super::ops;
use super::overlay::Search;
use super::switch_form;
use super::way::change::{self, Change};
use super::way::choose;
use super::way::made;
use super::way::options;
use super::way::press;
use super::way::script;
use super::way::search::Search as Cache;
use super::way::sheet::{self, Find, Step};
use super::way::watch::Teach;
use super::way::{OneOf, Only, Page, Tried, Way};
use super::{ButtonsView, Snapshot};
use crate::host::MacroHandles;
use crate::macros::model::MacroForm;

/// How soon the watch of a switch is read again: the looks come twice a second.
const WATCH_REFRESH: Duration = Duration::from_millis(250);

impl ButtonsView {
    /// "New button": the way opens, with `typed` in its search field.
    pub(crate) fn open_way(&mut self, ctx: &Context, typed: &str) {
        // Its button goes to the first free place, unless a free one was pressed.
        self.new_place = None;
        // What this PC can do with a program is asked again, in the background, when a way opens.
        super::way::reach::ask_if_due(ctx);
        self.edit.recording = false;
        self.all_decks = None;
        self.programs.refresh_once(ctx);
        let mut field = Search::open(ctx);
        field.query = typed.to_string();
        self.way = Some(Way::open(field, Cache::read()));
        ctx.request_repaint();
    }

    /// "Change" on the chosen stored button: the way opens at the page of its
    /// kind, with the button as it is now. Nothing is stored until a choice is
    /// taken; Esc, the X and a press beside the sheet leave the button as it was.
    pub(crate) fn open_way_change(&mut self, ctx: &Context, store: &MacroStore, snap: &Snapshot) {
        let Some(item) = self.edit.item.clone() else {
            return;
        };
        self.flush_before_leaving(store, snap);
        self.edit.recording = false;
        self.all_decks = None;
        self.programs.refresh_once(ctx);
        let change = Change {
            item,
            choice: self.edit.choice,
            form: self.edit.form.clone(),
        };
        // Closing the sheet gives the keyboard back to the Change button that opened it.
        let mut field = self.way_field(ctx);
        field.return_to = Some(Id::NULL.with("buttons-edit-change"));
        self.way = Some(Way::changing(change, field, Cache::read()));
        ctx.request_repaint();
    }

    /// An option of the chosen button that needs a page of the way, which opens
    /// over the column on its own: the watch of "Show on and off", the script
    /// that turns it off, or the keys for turning a wheel left. What is answered
    /// there is stored at once; Esc leaves the button as it was.
    pub(crate) fn open_way_option(
        &mut self,
        ctx: &Context,
        store: &MacroStore,
        snap: &Snapshot,
        go: options::Go,
    ) {
        let Some(item) = self.edit.item.clone() else {
            return;
        };
        self.flush_before_leaving(store, snap);
        self.edit.recording = false;
        self.all_decks = None;
        self.programs.refresh_once(ctx);
        let change = Change {
            item,
            choice: self.edit.choice,
            form: self.edit.form.clone(),
        };
        let field = self.way_field(ctx);
        let results = Cache::read();
        let way = match go {
            options::Go::Watch => {
                let looks = self.looks_for_show_once();
                let now = ctx.input(|input| input.time);
                let mut way = Way::showing_once(change, field, results);
                way.teach = Some(Teach::start(now, looks));
                way
            }
            options::Go::OffScript => Way::writing_off(change, field, results),
            options::Go::Wheel => Way::turning_left(change, field, results),
            options::Go::Program(kind) => {
                return self.open_way_program(ctx, store, snap, kind);
            }
            options::Go::Keys => return self.wheel_to_keys(ctx, store, snap),
        };
        self.way = Some(way);
        ctx.request_repaint();
    }

    /// "Use it as a wheel" switched off: a button of the keys for turning right.
    fn wheel_to_keys(&mut self, ctx: &Context, store: &MacroStore, snap: &Snapshot) {
        let Some(level) = self.edit.form.level.clone() else {
            return;
        };
        let (choice, form) = press::keys_form(&level.right);
        let Some(item) = self.edit.item.clone() else {
            return;
        };
        let change = Change {
            item,
            choice: self.edit.choice,
            form: self.edit.form.clone(),
        };
        self.apply_change(ctx, store, snap, &change, choice, &form);
    }

    /// "More" in the column: "Choose a picture" opens as the sheet for this button,
    /// on its own. A picture chosen is stored at once and closes the sheet; Esc
    /// closes it and leaves the button as it was.
    pub(crate) fn open_way_pictures(&mut self, ctx: &Context, store: &MacroStore, snap: &Snapshot) {
        let Some(item) = self.edit.item.clone() else {
            return;
        };
        self.flush_before_leaving(store, snap);
        self.edit.recording = false;
        let change = Change {
            item,
            choice: self.edit.choice,
            form: self.edit.form.clone(),
        };
        let mut field = self.way_field(ctx);
        field.return_to = Some(Id::NULL.with("buttons-edit-more-pictures"));
        self.way = Some(Way::picturing(change, field, Cache::read()));
        ctx.request_repaint();
    }

    /// "Change" of a program option in the column: "In which program?" for that
    /// option, over the column. The program chosen is stored at once.
    pub(crate) fn open_way_program(
        &mut self,
        ctx: &Context,
        store: &MacroStore,
        snap: &Snapshot,
        kind: OneOf,
    ) {
        let Some(item) = self.edit.item.clone() else {
            return;
        };
        self.flush_before_leaving(store, snap);
        self.edit.recording = false;
        let change = Change {
            item,
            choice: self.edit.choice,
            form: self.edit.form.clone(),
        };
        let mut field = self.way_field(ctx);
        field.return_to = Some(Id::NULL.with("buttons-edit-program-option"));
        self.way = Some(Way::choosing_program(change, kind, field, Cache::read()));
        ctx.request_repaint();
    }

    /// A program is chosen for a keys button or a mic of the stored button being
    /// changed: it is stored at once, as a picture is.
    fn apply_only(
        &mut self,
        ctx: &Context,
        store: &MacroStore,
        snap: &Snapshot,
        change: &Change,
        kind: OneOf,
        only: &Only,
    ) {
        if self.edit.item.as_ref() != Some(&change.item) {
            return;
        }
        options::set_program(kind, &mut self.edit.form, Some(only.to.clone()));
        self.apply_touch(
            store,
            snap,
            Touch {
                now: true,
                ..Touch::default()
            },
        );
        ctx.request_repaint();
    }

    /// A picture is chosen for the stored button being changed: it is stored at once.
    fn apply_picture(
        &mut self,
        ctx: &Context,
        store: &MacroStore,
        snap: &Snapshot,
        change: &Change,
        name: &str,
    ) {
        if self.edit.item.as_ref() != Some(&change.item) {
            return;
        }
        if made::picture_of_form(&self.edit.form) == name {
            return;
        }
        self.edit.form.icon = format!(":{name}");
        self.edit.form.site_icon = None;
        self.apply_touch(
            store,
            snap,
            Touch {
                now: true,
                ..Touch::default()
            },
        );
        ctx.request_repaint();
    }

    /// The field of a way opened from the column: the keyboard goes back to what
    /// has opened the sheet when it closes.
    fn way_field(&self, ctx: &Context) -> Search {
        Search::open(ctx)
    }

    /// Draws the way over `area`, the content area, and acts on what it asks.
    pub(crate) fn show_way(
        &mut self,
        ctx: &Context,
        handles: &MacroHandles,
        runtime: Option<&Handle>,
        snap: &Snapshot,
        area: Rect,
    ) {
        let store = handles.store.as_ref();
        let Some(mut way) = self.way.take() else {
            return;
        };
        // A button that is gone meanwhile (deleted elsewhere) cannot be changed: the sheet closes,
        // and the keyboard goes to the deck, as the column does.
        if way
            .change
            .as_ref()
            .is_some_and(|change| !stored_now(change, snap))
        {
            end_try(handles, &mut way);
            self.close_way(ctx, &way);
            return;
        }
        // A try is ended with its run when its page is left: Back from the last page ends it.
        if way.page() != &Page::Last {
            end_try(handles, &mut way);
        }
        way.shown = self.way_outcome(&way, snap);
        way.here = self.music_on_open_deck(snap);
        let mic = way
            .made
            .as_ref()
            .and_then(|made| made.form.of.as_ref())
            .and_then(|of| handles.service.program_mic_now(of));
        way.shown_next = way
            .shown
            .as_ref()
            .and_then(|outcome| edit_model::next_call_line(outcome, mic));
        // The watch of a switch reads the looks of the PC on every frame it is shown.
        let now = ctx.input(|input| input.time);
        let on_watch = way.page() == &Page::Teach;
        if let Some(teach) = way.teach.as_mut() {
            teach.feed(now);
        }
        if on_watch {
            ctx.request_repaint_after(WATCH_REFRESH);
        }
        match sheet::show(
            ctx,
            &mut way,
            &mut self.programs,
            &mut self.levels,
            sheet_area(area),
        ) {
            Step::Stay | Step::Forward(_) => self.way = Some(way),
            Step::Closed => {
                end_try(handles, &mut way);
                self.close_way(ctx, &way);
            }
            Step::Take(choice, form) => match way.change.clone() {
                // A change is made at once, and the sheet closes with "Saved" in the column.
                Some(change) => {
                    end_try(handles, &mut way);
                    self.apply_change(ctx, store, snap, &change, choice, &form);
                    self.close_way(ctx, &way);
                }
                // The made button is kept in the way until it is added; nothing is stored.
                None => {
                    way.choose(choice, *form);
                    // A wheel switched on over "This is your button" goes back to it.
                    if matches!(way.page(), Page::WheelLeft(_)) && way.under() == Some(&Page::Last)
                    {
                        way.back();
                    } else {
                        way.forward(Page::Last);
                    }
                    self.way = Some(way);
                }
            },
            Step::Show(id) => {
                // "Music on your deck" when the deck has one: the way closes and that tile is chosen.
                end_try(handles, &mut way);
                self.close_way(ctx, &way);
                let item = Item::Stored(id);
                self.chosen = Some(item.clone());
                self.load_edit(Some(item.clone()), snap);
                self.reveal_to = Some(item);
                self.reveal_from = self.chosen.clone();
                self.keyboard.to_chosen = true;
                ctx.request_repaint();
            }
            Step::Watch => {
                // The watch starts, and reads the PC from now on.
                let looks = self.looks_for_show_once();
                way.teach = Some(Teach::start(now, looks));
                way.forward(Page::Teach);
                self.way = Some(way);
            }
            Step::Know(seen) => match way.change.clone() {
                Some(change) => {
                    if self.edit.item.as_ref() == Some(&change.item) {
                        switch_form::know(&mut self.edit.form, seen.as_ref());
                        let choice = self.edit.choice;
                        self.changed(store, snap, choice);
                    }
                    self.close_way(ctx, &way);
                }
                None => {
                    if let Some(made) = way.made.as_mut() {
                        switch_form::know(&mut made.form, seen.as_ref());
                    }
                    way.back();
                    self.way = Some(way);
                }
            },
            Step::OffScript(text) => match way.change.clone() {
                Some(change) => {
                    if self.edit.item.as_ref() == Some(&change.item) {
                        switch_form::set_off_script(&mut self.edit.form, &text);
                        let choice = self.edit.choice;
                        self.changed(store, snap, choice);
                    }
                    self.close_way(ctx, &way);
                }
                None => {
                    if let Some(made) = way.made.as_mut() {
                        switch_form::set_off_script(&mut made.form, &text);
                    }
                    way.back();
                    self.way = Some(way);
                }
            },
            Step::Find(kind) => {
                // The way stays open behind the file window: a cancelled window leaves it as it was.
                if self.files.there_is_a_window() {
                    let (folder, title) = match kind {
                        Find::Program => (false, "Choose a program"),
                        Find::Folder => (true, "Choose a folder"),
                        Find::Script => (false, "Choose a script"),
                    };
                    self.files.start(ctx, Purpose::Way(kind), folder, title);
                    self.way = Some(way);
                } else {
                    // Without a file window the path is written on a page of the way.
                    way.forward(Page::Path(kind));
                    self.way = Some(way);
                }
            }
            Step::Picture(name) => {
                if let Some(change) = way.change.clone() {
                    self.apply_picture(ctx, store, snap, &change, &name);
                    self.close_way(ctx, &way);
                } else {
                    self.way = Some(way);
                }
            }
            // The program of the keys page is kept by the page until the keys are used.
            Step::OnlyIn(kind, only)
                if way.under().is_some_and(|under| {
                    kind == OneOf::Keys && matches!(under, Page::Keys { .. })
                }) =>
            {
                way.back();
                way.keys_only(Some(only));
                way.focus_keys = true;
                self.way = Some(way);
            }
            Step::OnlyIn(kind, only) => match way.change.clone() {
                // The stored button takes the program at once, and the sheet closes.
                Some(change) => {
                    end_try(handles, &mut way);
                    self.apply_only(ctx, store, snap, &change, kind, &only);
                    self.close_way(ctx, &way);
                }
                // A made button takes it, and the way goes back to its last page.
                None => {
                    if let Some(made) = way.made.as_mut() {
                        options::set_program(kind, &mut made.form, Some(only.to));
                    }
                    way.back();
                    self.way = Some(way);
                }
            },
            Step::Path(kind, path) => {
                self.way = Some(way);
                self.way_file_chosen(ctx, store, snap, kind, path);
            }
            Step::Add => {
                way.note = None;
                match self.add_made(ctx, store, snap, &mut way) {
                    Ok(()) => {
                        end_try(handles, &mut way);
                        self.close_way(ctx, &way);
                        self.start_flight(ctx, way);
                    }
                    Err(message) => {
                        way.note = Some(message);
                        self.way = Some(way);
                    }
                }
            }
            Step::Try(confirmed) => {
                self.try_made(handles, runtime, snap, &mut way, confirmed);
                self.way = Some(way);
            }
            Step::Stop => {
                // The run is asked to end; what it says is read from the runs, as any try is.
                if let Tried::Run(run_id) = &way.tried {
                    handles.service.stop_run(run_id);
                }
                self.way = Some(way);
            }
        }
        ctx.request_repaint();
    }

    /// "Try it" of the made button: it runs without being stored. A button that
    /// asks first asks, unless the question was answered yes. What it did is kept
    /// in the way, and shown under the sentence.
    fn try_made(
        &mut self,
        handles: &MacroHandles,
        runtime: Option<&Handle>,
        snap: &Snapshot,
        way: &mut Way,
        confirmed: bool,
    ) {
        let Some(made) = way.made.clone() else {
            return;
        };
        if made.form.confirm && !confirmed {
            way.tried = Tried::Asking;
            return;
        }
        let form = edit_save::stored_form(&made.form);
        if let Some(reason) = edit_save::not_ready_of(made.choice, &form, &snap.defs) {
            way.tried = Tried::Refused(Outcome::NotReady {
                reason: edit_model::sentence(&reason),
            });
            return;
        }
        let ids: Vec<String> = snap.defs.iter().map(|d| d.id.clone()).collect();
        let definition = form.to_definition(&ids);
        // The try before this one is ended first: one try is shown at a time.
        end_try(handles, way);
        // Runs spawn tasks on the host runtime, so it must be entered here.
        let _entered = runtime.map(Handle::enter);
        way.tried = match handles.service.run_unstored(definition, confirmed) {
            Ok(ack) => Tried::Run(ack.run_id),
            Err(error) => Tried::Refused(refused_outcome(error)),
        };
    }

    /// What the last try shows now: the run that was started, read from the
    /// runs of the service, or why it did not start.
    fn way_outcome(&self, way: &Way, snap: &Snapshot) -> Option<Outcome> {
        let made = way.made.as_ref()?;
        match &way.tried {
            Tried::Nothing | Tried::Asking => None,
            Tried::Refused(outcome) => Some(outcome.clone()),
            Tried::Run(run_id) => {
                let program = made.form.kind == MacroKind::Command;
                let outcome = match snap.runs.iter().find(|run| run.run_id == *run_id) {
                    Some(run) => edit_model::named_failure(
                        outcome_of(run, snap.now, program),
                        made.form.to.as_ref(),
                        self.programs.list(),
                    ),
                    None => Outcome::Running {
                        elapsed: "0:00".to_string(),
                    },
                };
                Some(edit_model::folder_outcome(
                    outcome,
                    made.choice == Choice::Folder,
                ))
            }
        }
    }

    /// There is no file window after all: the page of the way that asked for a
    /// file writes its path instead, and stays where it was until one is written.
    pub(crate) fn way_path_wanted(&mut self, kind: Find) {
        if let Some(way) = self
            .way
            .as_mut()
            .filter(|way| !matches!(way.page(), Page::Path(_)))
        {
            way.note = None;
            way.forward(Page::Path(kind));
        }
    }

    /// The way is gone: the keyboard goes back to what opened it.
    fn close_way(&mut self, ctx: &Context, way: &Way) {
        // The control of a button not stored yet is read only while its way is open.
        self.levels.preview(None);
        self.keyboard.window_closing = true;
        self.keyboard.give_back = way.field.return_to;
        ctx.request_repaint();
    }

    /// The file the way asked for, from the file window or a path written: a
    /// program or a folder becomes the made button and the way goes on to its
    /// last page, or, for a change, is made at once; a script's file fills the
    /// script editor. A path page goes back to the page it was asked from.
    /// Without a way open the answer is dropped.
    pub(crate) fn way_file_chosen(
        &mut self,
        ctx: &Context,
        store: &MacroStore,
        snap: &Snapshot,
        kind: Find,
        path: std::path::PathBuf,
    ) {
        let Some(mut way) = self.way.take() else {
            return;
        };
        let on_path = matches!(way.page(), Page::Path(_));
        if kind == Find::Script {
            match script::read_file(&path) {
                Ok(text) => {
                    way.note = None;
                    way.script = text;
                    if on_path {
                        way.back();
                    }
                }
                Err(words) => way.note = Some(words.to_string()),
            }
        } else {
            let made = match kind {
                Find::Program => choose::program_file(&path),
                Find::Folder => choose::folder_file(&path),
                Find::Script => unreachable!("a script's file is read above"),
            };
            match made {
                Ok((choice, form)) => {
                    way.note = None;
                    if on_path {
                        way.back();
                    }
                    match way.change.clone() {
                        Some(change) => {
                            self.apply_change(ctx, store, snap, &change, choice, &form);
                            self.close_way(ctx, &way);
                            ctx.request_repaint();
                            return;
                        }
                        None => {
                            way.choose(choice, *form);
                            way.forward(Page::Last);
                        }
                    }
                }
                // A file that is refused is said on the path page, where another path can be written.
                Err(words) => {
                    way.note = Some(words.to_string());
                    if !on_path {
                        way.forward(Page::Path(kind));
                    }
                }
            }
        }
        self.way = Some(way);
        ctx.request_repaint();
    }

    /// A change of the chosen stored button, taken on the sheet: the button
    /// becomes `choice` as `taken` makes it, keeping what the person set (see
    /// `way::change::made_form`), and is stored at once ("Saved" shows). Nothing
    /// happens when the column no longer shows that button.
    fn apply_change(
        &mut self,
        ctx: &Context,
        store: &MacroStore,
        snap: &Snapshot,
        change: &Change,
        choice: Choice,
        taken: &MacroForm,
    ) {
        if self.edit.item.as_ref() != Some(&change.item) {
            return;
        }
        let from = self.filled_now();
        self.edit.form = change::made_form(&self.edit.form, &from, taken, choice);
        self.changed(store, snap, choice);
        self.keyboard.to_chosen = true;
        ctx.request_repaint();
    }

    /// The id of the Music tile on the open deck, when it has one.
    fn music_on_open_deck(&self, snap: &Snapshot) -> Option<String> {
        let group = edit_model::group_of_page(self.open.as_deref()?);
        snap.defs
            .iter()
            .find(|def| def.kind == MacroKind::Music && def.group == group)
            .map(|def| def.id.clone())
    }

    /// "Add to my deck": the made button is stored at the end of the open deck and
    /// chosen. A save that fails says why and keeps everything; nothing is left
    /// behind in the deck.
    fn add_made(
        &mut self,
        ctx: &Context,
        store: &MacroStore,
        snap: &Snapshot,
        way: &mut Way,
    ) -> Result<(), String> {
        let Some(made) = way.made.clone() else {
            return Err("Choose what the button does first.".to_string());
        };
        let page = self.open.clone().unwrap_or_default();
        // Both buttons of "Two buttons" are checked before either is stored.
        let prepared = |made: &crate::buttons::way::Made| -> Result<MacroForm, String> {
            let mut form = made.form.clone();
            if form.label.trim().is_empty() {
                form.label = "Button".to_string();
            }
            form.group = edit_model::group_of_page(&page);
            let form = edit_save::stored_form(&form);
            if let Some(reason) = edit_save::not_ready_of(made.choice, &form, &snap.defs) {
                return Err(edit_model::note_for(&reason, false));
            }
            Ok(form)
        };
        let form = prepared(&made)?;
        let second = way.also.as_ref().map(prepared).transpose()?;
        let id = crate::macros::ops::save(store, &form, &snap.defs)?;
        let mut ids = vec![id.clone()];
        let mut names = vec![form.label.clone()];
        if let (Some(second), Some(also)) = (second.as_ref(), way.also.as_ref()) {
            let defs = store.list();
            match crate::macros::ops::save(store, second, &defs) {
                Ok(second_id) => {
                    ids.push(second_id);
                    names.push(also.form.label.clone());
                }
                Err(error) => {
                    // The first one is not left behind without its other half.
                    let _ = ops::delete_button(store, &id);
                    return Err(error);
                }
            }
        }
        self.settle_place(store, snap, &page)?;
        // Made on a free place of the grid: the button stands there.
        if let Some(to) = self.new_place.take() {
            self.put_new(store, &Snapshot::after(snap, store), &page, &id, to)?;
        }
        let now = Snapshot::after(snap, store);
        let items = model::page_items(&now.stored_pairs(), &page);
        let defs = store.list();
        self.commit(store, &defs, &items)?;
        self.load_edit(Some(Item::Stored(id.clone())), &now);
        self.chosen = Some(Item::Stored(id.clone()));
        // Each button added counts for the tip under the title, as one button does.
        self.made = self.made.saturating_add(ids.len() as u32);
        // The button added last is shown in the tray, and stays shown while the tray changes height.
        self.reveal_to = Some(Item::Stored(ids.last().unwrap_or(&id).clone()));
        self.reveal_from = self.chosen.clone();
        if ids.len() > 1 {
            // One Undo takes both away.
            self.undo = Some((
                Undo::Added {
                    ids,
                    page: page.clone(),
                    names: names.join(" and "),
                },
                snap.clock,
            ));
        }
        self.keyboard.reveal = true;
        self.keyboard.to_chosen = true;
        ctx.request_repaint();
        Ok(())
    }
}

/// The area the sheet covers: the content area with its margins, as the large editor does.
pub(crate) fn sheet_area(area: Rect) -> Rect {
    area.expand2(eframe::egui::vec2(
        f32::from(crate::app::PAGE_MARGIN_SIDE),
        f32::from(crate::app::PAGE_MARGIN),
    ))
}

/// A try that the way leaves behind (its page is left, the sheet closes, the
/// button is added, or a newer try starts) is ended with its run. A script
/// stops; a program or a website stays open, as the host keeps it.
fn end_try(handles: &MacroHandles, way: &mut Way) {
    if let Tried::Run(run_id) = std::mem::take(&mut way.tried) {
        handles.service.stop_run(&run_id);
    }
}

/// Whether the button a change was opened for is still stored.
fn stored_now(change: &Change, snap: &Snapshot) -> bool {
    match &change.item {
        Item::Stored(id) => snap.definition(id).is_some(),
    }
}
