//! What the Edit button column writes, and when. A change is stored through the
//! same save as the old editor (`macros::ops::save`), so the host validates the
//! whole file, writes it with a backup and tells the phones. A state that cannot
//! be stored (no program, half an address, no key, no script) is not written:
//! the button keeps what was stored, and a soft line says what is missing.

use deck_host::macros::MacroDefinition;
use deck_host::macros::MacroStore;
use deck_host::macros::registry::MacroKind;

use super::choices::{self, Choice};
use super::edit_model::{group_of_page, looks_like, missing_reason, note_for};
use super::model::{self, Item};
use super::{ButtonsView, Snapshot, ops as deck_ops};
use crate::macros::address::shown_address;
use crate::macros::model::MacroForm;
use crate::macros::ops;

/// The colour of a new button: slate, as the picture set's new button has it.
const NEW_COLOUR: &str = "#D5DDEE";

/// The form of a new button on `page`: "New button", a star, slate.
pub fn new_form(page: &str) -> MacroForm {
    MacroForm {
        label: "New button".to_string(),
        icon: ":star".to_string(),
        colour: NEW_COLOUR.to_string(),
        group: group_of_page(page),
        ..MacroForm::default()
    }
}

/// The form as it is stored: a blank name becomes "Button", and a script with no
/// chosen interpreter takes the one its text looks like.
/// The colour a tile that only shows is stored with: the host's default, which the file
/// does not write, so that no colour is written for it.
const NO_COLOUR: &str = "#5EEAD4";

pub fn stored_form(form: &MacroForm) -> MacroForm {
    let mut form = super::switch_form::tidy(form);
    // A tile that only shows has no question, no picture and no colour: none is written, whatever was chosen before.
    if matches!(form.kind, MacroKind::Music | MacroKind::Limits) {
        form.confirm = false;
        form.switch = None;
        form.hold = false;
        form.icon.clear();
        form.site_icon = None;
        form.colour = NO_COLOUR.to_string();
    }
    // A timer tile: no question, no picture, no switch; its colour stays (the host takes one for it).
    if form.kind == MacroKind::Timer {
        form.confirm = false;
        form.switch = None;
        form.hold = false;
        form.icon.clear();
        form.site_icon = None;
    }
    if form.label.trim().is_empty() {
        form.label = "Button".to_string();
    }
    if form.kind == MacroKind::Script && form.interpreter.is_none() {
        form.interpreter = Some(looks_like(&form.script));
    }
    form
}

/// The form that shows a stored button: its website is shown without the https://
/// it was stored with (see `shown_address`).
pub fn form_of_stored(definition: &MacroDefinition) -> MacroForm {
    let mut form = MacroForm::from_definition(definition);
    form.url = shown_address(&definition.url);
    form
}

/// The reason a button of `choice` cannot be stored yet.
pub fn not_ready_of(
    choice: Choice,
    form: &MacroForm,
    others: &[MacroDefinition],
) -> Option<String> {
    if choice == Choice::Folder && choices::folder_path(form).is_none() {
        let reason = if form.program.trim().is_empty() {
            "choose a folder or a file first."
        } else if cfg!(windows) {
            "write the whole path, with the drive letter."
        } else {
            "write the whole path, starting with /."
        };
        return Some(reason.to_string());
    }
    not_ready(form, others)
}

/// The reason the form cannot be stored yet, against the other stored buttons.
pub fn not_ready(form: &MacroForm, others: &[MacroDefinition]) -> Option<String> {
    missing_reason(&form.validate(others))
}

impl ButtonsView {
    /// Stores the column's form for the chosen button. Returns nothing: the
    /// outcome shows as "Saved", or as the note under the fields.
    pub(crate) fn store_edit(&mut self, store: &MacroStore, snap: &Snapshot) {
        self.edit.dirty_at = None;
        let Some(item) = self.edit.item.clone() else {
            return;
        };
        let form = stored_form(&self.edit.named_form());
        let Item::Stored(id) = item;
        self.store_stored(store, snap, &id, form);
    }

    /// A stored button: the same id, written in place. A button that is no longer
    /// in the file is left alone, so that nothing is brought back.
    fn store_stored(&mut self, store: &MacroStore, snap: &Snapshot, id: &str, mut form: MacroForm) {
        if snap.definition(id).is_none() {
            return;
        }
        form.id = id.to_string();
        let others: Vec<MacroDefinition> = snap
            .defs
            .iter()
            .filter(|definition| definition.id != id)
            .cloned()
            .collect();
        if let Some(reason) = not_ready_of(self.edit.choice, &form, &others) {
            self.edit.note = Some(note_for(&reason, true));
            return;
        }
        match ops::save(store, &form, &snap.defs) {
            Ok(_) => {
                self.edit.note = None;
                self.edit.saved_at = Some(snap.clock);
                self.edit.loaded = store.list().into_iter().find(|d| d.id == id);
            }
            Err(message) => self.edit.note = Some(message),
        }
    }

    /// A new button: stored once its fields can do something, in the place it has on its page.
    /// Moves the chosen button to `page`, at its end, and the window follows it
    /// there. The deck it leaves stays, even when that empties it.
    pub(crate) fn move_edit_to_page(&mut self, store: &MacroStore, snap: &Snapshot, page: &str) {
        let Some(item) = self.edit.item.clone() else {
            return;
        };
        let from = self.page_of_form();
        if from == page {
            return;
        }
        let group_before = self.edit.form.group.clone();
        let place_before = self.edit.form.place;
        self.edit.form.group = group_of_page(page);
        // In another deck it takes the first free place.
        self.edit.form.place = Default::default();
        self.open = Some(page.to_string());
        let Item::Stored(id) = &item;
        self.store_edit(store, snap);
        let now = Snapshot::after(snap, store);
        if !now
            .definition(id)
            .is_some_and(|d| model::page_of_group(&d.group) == page)
        {
            // Not stored (a missing part): the button stays where it was.
            self.edit.form.group = group_before;
            self.edit.form.place = place_before;
            self.open = Some(from);
            return;
        }
        let before = self.stored_after(&now, page);
        if let Err(message) = deck_ops::move_button(store, id, page, before.as_deref()) {
            self.edit.note = Some(message);
        }
        self.edit.loaded = store.list().into_iter().find(|d| d.id == *id);
        let now = Snapshot::after(snap, store);
        if model::page_items(&now.stored_pairs(), &from).is_empty() {
            self.keep_deck(&from);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::macros::model::MacroForm;
    use deck_host::macros::script::Interpreter;

    #[test]
    fn a_new_button_is_named_star_and_slate_on_its_page() {
        let form = new_form("Stream");
        assert_eq!(form.label, "New button");
        assert_eq!(
            form.icon, ":star",
            "pictures from the set are stored with a colon"
        );
        assert_eq!(form.colour, "#D5DDEE");
        assert_eq!(form.group, "Stream");
        assert_eq!(new_form(model::UNGROUPED_PAGE).group, "");
    }

    #[test]
    fn a_blank_name_is_stored_as_button_and_a_script_takes_the_interpreter_it_looks_like() {
        let form = MacroForm {
            label: "  ".into(),
            kind: MacroKind::Script,
            script: "import os\nprint(1)".into(),
            ..MacroForm::default()
        };
        let stored = stored_form(&form);
        assert_eq!(stored.label, "Button");
        assert_eq!(stored.interpreter, Some(Interpreter::Python));
        assert_eq!(
            form.interpreter, None,
            "the typed form itself is not changed"
        );
    }

    #[test]
    fn a_program_that_is_empty_is_not_ready_with_the_short_reason() {
        let form = MacroForm {
            label: "Browser".into(),
            ..MacroForm::default()
        };
        assert_eq!(
            not_ready(&form, &[]).as_deref(),
            Some("choose a program first.")
        );
        let ready = MacroForm {
            label: "Browser".into(),
            program: "firefox".into(),
            ..MacroForm::default()
        };
        assert_eq!(not_ready(&ready, &[]), None);
    }

    #[test]
    fn a_half_address_is_not_ready_and_a_web_address_is_stored_with_its_scheme() {
        let half = MacroForm {
            label: "Video".into(),
            kind: MacroKind::Url,
            url: "https://".into(),
            ..MacroForm::default()
        };
        assert_eq!(
            not_ready(&half, &[]).as_deref(),
            Some("this is not a web address.")
        );
        let full = MacroForm {
            url: "youtube.com".into(),
            ..half
        };
        assert_eq!(not_ready(&full, &[]), None);
        assert_eq!(full.to_definition(&[]).url, "https://youtube.com");
    }

    #[test]
    fn keys_and_a_script_wait_until_they_have_something() {
        let keys = MacroForm {
            label: "Copy".into(),
            kind: MacroKind::Hotkey,
            ..MacroForm::default()
        };
        assert_eq!(
            not_ready(&keys, &[]).as_deref(),
            Some("press the keys first.")
        );
        let script = MacroForm {
            label: "Tidy".into(),
            kind: MacroKind::Script,
            ..MacroForm::default()
        };
        assert_eq!(
            not_ready(&stored_form(&script), &[]).as_deref(),
            Some("write the script first.")
        );
    }

    /// A tile that only shows is stored with no question, picture or colour, whatever
    /// was chosen before it: the host would refuse the question and writes no colour
    /// that is the default.
    #[test]
    fn a_tile_is_stored_without_a_question_a_picture_or_a_colour() {
        for kind in [MacroKind::Music, MacroKind::Limits] {
            let mut form = new_form("Stream");
            form.kind = kind;
            form.confirm = true;
            form.hold = true;
            form.icon = ":gauge".to_string();
            form.site_icon = Some("abc".to_string());
            form.colour = "#FF0000".to_string();
            let stored = stored_form(&form);
            assert!(!stored.confirm, "{kind:?} asks no question");
            assert!(!stored.hold);
            assert_eq!(stored.icon, "", "{kind:?} has no picture");
            assert!(stored.site_icon.is_none());
            assert_eq!(
                stored.colour, "#5EEAD4",
                "{kind:?} has the host's default colour"
            );
        }
    }

    /// A timer tile has no question and no picture, but keeps its colour: the host takes a colour for it.
    #[test]
    fn a_timer_tile_is_stored_without_a_question_or_a_picture_and_keeps_its_colour() {
        let mut form = new_form("Tea");
        form.kind = MacroKind::Timer;
        form.confirm = true;
        form.hold = true;
        form.icon = ":timer".to_string();
        form.site_icon = Some("abc".to_string());
        form.colour = "#AC93FF".to_string();
        let stored = stored_form(&form);
        assert!(!stored.confirm, "a timer asks no question");
        assert!(!stored.hold);
        assert_eq!(stored.icon, "", "a timer has no picture of its own");
        assert!(stored.site_icon.is_none());
        assert_eq!(stored.colour, "#AC93FF");
    }

    /// A button that is not a tile keeps its picture and colour as they are.
    #[test]
    fn a_button_keeps_its_picture_and_colour() {
        let mut form = new_form("Stream");
        form.kind = MacroKind::Command;
        form.icon = ":gauge".to_string();
        form.colour = "#FF0000".to_string();
        let stored = stored_form(&form);
        assert_eq!(stored.icon, ":gauge");
        assert_eq!(stored.colour, "#FF0000");
    }
}
