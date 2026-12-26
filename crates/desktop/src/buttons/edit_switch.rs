//! The fields of a button that shows on and off, under "More ways": the way it
//! knows that it is on, the check of its own, and the two words. Under "More",
//! the press for off. The presses reuse the fields of "Press keys", "Open a
//! program" and "Script"; the choosing is in `switch_form`.

use deck_host::programs::Program;
use eframe::egui::{Id, Rect, Ui, pos2};

use super::edit::{EditState, GAP, Menu, Touch};
use super::edit_fields::{self, Around, Wish};
use super::edit_parts::{self, note, place, row};
use super::edit_script;
use super::programs::Programs;
use super::switch_form::{self, PRESSES, WAYS};
use super::way::options;
use super::widgets::{self, BOX_PADDING};
use crate::look::chooser;
use crate::look::colors::{SOFT, TEXT};
use crate::look::fonts;
use crate::look::seg::{self, Seg};
use crate::macros::model::MacroForm;

/// The height of the place of a script, and of the row of a chosen program.
const SCRIPT_HEIGHT: f32 = 120.0;
const PICKED_HEIGHT: f32 = 48.0;
/// What "Show on and off" says it knows the state by, in one line.
pub fn switch_line(form: &MacroForm, list: &[Program]) -> String {
    let way = switch_form::way_index(form);
    let name = switch_form::way_program_shown(form, list)
        .unwrap_or_else(|| "the program you chose".to_string());
    match way {
        Some(0) => format!("It knows it by: {name} uses the mic."),
        Some(1) => format!("It knows it by: {name} uses a camera."),
        Some(2) => format!("It knows it by: {name} is running."),
        Some(3) => format!("It knows it by: {name} plays sound."),
        Some(4) => "It knows it by: your own check.".to_string(),
        _ => "It remembers your last press.".to_string(),
    }
}

/// "How the switch knows that it is on", under "More ways": the way, with its program or its check,
/// with its program or its check.
pub fn by_hand(ui: &mut Ui, edit: &mut EditState, around: &mut Around) -> (Touch, Option<Wish>) {
    let mut touch = Touch::default();
    let mut wish = None;
    options::wish_frame(ui, |ui| {
        options::wish_words(
            ui,
            "It is on when",
            "The way DrawerDeck knows that it is on.",
        );
        ui.add_space(options::WISH_MARGIN);
        let shown = switch_form::way_index(&edit.form).map_or("Choose one", |at| WAYS[at]);
        let at = row(ui, chooser::HEIGHT);
        let hit = chooser::chooser(
            &mut place(ui, at),
            Id::NULL.with("buttons-edit-way"),
            "It is on when",
            shown,
            at.width(),
            edit.menu == Some(Menu::Way),
        );
        if hit.acted {
            edit.open_menu(Menu::Way, hit.response.rect);
        }
        ui.add_space(GAP);
        match switch_form::way_index(&edit.form) {
            Some(0) => {
                around.programs.ensure_mic(ui.ctx());
                if program_row(
                    ui,
                    "Which program uses the mic",
                    switch_form::way_program_shown(&edit.form, around.programs.list()),
                    "buttons-edit-way-program",
                ) {
                    wish = Some(Wish::ChooseSwitchWay);
                }
                if around.programs.mic_unknown() {
                    note(
                        ui,
                        "This PC cannot tell which programs use the mic, so this way cannot turn the button on.",
                        SOFT,
                    );
                }
            }
            Some(1) => {
                if program_row(
                    ui,
                    "Which program has a camera open",
                    switch_form::way_program_shown(&edit.form, around.programs.list()),
                    "buttons-edit-way-program",
                ) {
                    wish = Some(Wish::ChooseSwitchWay);
                }
            }
            Some(2) => {
                if program_row(
                    ui,
                    "Which program is running",
                    switch_form::way_program_shown(&edit.form, around.programs.list()),
                    "buttons-edit-way-program",
                ) {
                    wish = Some(Wish::ChooseSwitchWay);
                }
            }
            Some(3) => {
                if program_row(
                    ui,
                    "Which program plays sound",
                    switch_form::way_program_shown(&edit.form, around.programs.list()),
                    "buttons-edit-way-program",
                ) {
                    wish = Some(Wish::ChooseSwitchWay);
                }
            }
            Some(4) => touch = merge(touch, check(ui, edit, around)),
            Some(5) => note(
                ui,
                "Not known until the first press. Each press that works after that turns it.",
                SOFT,
            ),
            _ => {}
        }
    });
    (touch, wish)
}

/// A line that names the program chosen, with Choose at its right. True when
/// Choose was pressed.
fn program_row(ui: &mut Ui, heading: &str, name: Option<String>, salt: &str) -> bool {
    edit_parts::label(ui, heading);
    let at = row(ui, PICKED_HEIGHT);
    widgets::sunk(ui, at);
    let choose = widgets::right_button(ui, at, Id::NULL.with(salt), "Choose");
    let text = Rect::from_min_max(
        pos2(at.left() + BOX_PADDING, at.top()),
        pos2(choose.response.rect.left() - 8.0, at.bottom()),
    );
    let shown = name.unwrap_or_else(|| "No program yet".to_string());
    widgets::one_line(ui.painter(), text, &shown, fonts::text(15.0), TEXT);
    choose.acted
}

/// The check of a way: a script that ends well means on.
fn check(ui: &mut Ui, edit: &mut EditState, around: &mut Around) -> Touch {
    edit_parts::label(ui, "The check: a script that ends well means on");
    let mut text = switch_form::check_script(&edit.form);
    let at = row(ui, SCRIPT_HEIGHT);
    let response = edit_script::editor(
        &mut place(ui, at),
        &mut text,
        edit_script::SMALL_SIZE,
        edit_script::SMALL_LINE,
        "buttons-edit-check",
    );
    if response.changed() {
        switch_form::set_check_script(&mut edit.form, &text);
    }
    if std::mem::take(around.take_keyboard) {
        widgets::take_keyboard(ui, &response, around.take_keyboard);
    }
    Touch {
        typed: response.changed(),
        left: response.lost_focus(),
        now: false,
    }
}

/// "Something else for off": a switch that asks for another press when it is
/// on. Its press is chosen the way the press is.
pub fn more(ui: &mut Ui, edit: &mut EditState, programs: &Programs) -> (Touch, Option<Wish>) {
    let mut touch = Touch::default();
    let mut wish = None;
    let was = switch_form::off_index(&edit.form).is_some();
    let mut other = was;
    options::switch_box(
        ui,
        Id::NULL.with("buttons-edit-off"),
        "Something else for off",
        "Another press turns it off",
        &mut other,
        &mut |ui: &mut Ui| off_body(ui, edit, programs, &mut touch, &mut wish),
    );
    if other != was {
        if other {
            switch_form::set_off_press(&mut edit.form, 0);
        } else {
            switch_form::clear_off_press(&mut edit.form);
        }
        touch.now = true;
    }
    (touch, wish)
}

fn off_body(
    ui: &mut Ui,
    edit: &mut EditState,
    programs: &Programs,
    touch: &mut Touch,
    wish: &mut Option<Wish>,
) {
    edit_parts::label(ui, "A press for off does this");
    let at = row(ui, seg::SMALL_HEIGHT);
    let current = switch_form::off_index(&edit.form).unwrap_or(0);
    let picked = seg::seg_small(
        &mut place(ui, at),
        &Seg {
            id: Id::NULL.with("buttons-edit-off-press"),
            items: &PRESSES,
            chosen: current,
            enabled: true,
            width: at.width(),
            beside: seg::NAME_BESIDE,
        },
    );
    if let Some(index) = picked
        && index != current
    {
        switch_form::set_off_press(&mut edit.form, index);
        touch.now = true;
    }
    ui.add_space(GAP);
    match switch_form::off_index(&edit.form) {
        Some(0) => {
            edit_parts::label(ui, "Keys for off");
            let mut chord = switch_form::off_keys(&edit.form);
            let (recorded, _) = edit_fields::chord_field(
                ui,
                "buttons-edit-off-keys",
                &mut chord,
                &mut edit.recording_off,
            );
            if recorded {
                switch_form::set_off_keys(&mut edit.form, chord);
                touch.now = true;
            }
        }
        Some(1) => {
            if program_row(
                ui,
                "Which program for off",
                switch_form::off_program_shown(&edit.form, programs.list()),
                "buttons-edit-off-program",
            ) {
                *wish = Some(Wish::ChooseSwitchOff);
            }
        }
        Some(_) => {
            edit_parts::label(ui, "Script for off");
            let mut text = switch_form::off_script(&edit.form);
            let at = row(ui, SCRIPT_HEIGHT);
            let response = edit_script::editor(
                &mut place(ui, at),
                &mut text,
                edit_script::SMALL_SIZE,
                edit_script::SMALL_LINE,
                "buttons-edit-off-script",
            );
            if response.changed() {
                switch_form::set_off_script(&mut edit.form, &text);
            }
            *touch = merge(
                *touch,
                Touch {
                    typed: response.changed(),
                    left: response.lost_focus(),
                    now: false,
                },
            );
        }
        None => {}
    }
}

/// Two touches together: typed, left and now are each kept if either had them.
pub fn merge(a: Touch, b: Touch) -> Touch {
    Touch {
        typed: a.typed || b.typed,
        now: a.now || b.now,
        left: a.left || b.left,
    }
}

#[cfg(test)]
#[path = "edit_switch_tests.rs"]
mod tests;
