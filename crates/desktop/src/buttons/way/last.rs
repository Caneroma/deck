//! "This is your button": the third page of the way. The button as it is made,
//! its name, its picture (the one it has, six others that fit its kind, and
//! "All pictures"), its colour, "If you want" with the options of its kind, and
//! "Add to my deck" at the bottom right. The left column (the button, its
//! sentence and Try it) is in `sheet`, which calls `hero_key` for the button.
//! The name, the picture row and the colours are `look_parts`, shared with the
//! column of a chosen button.

use eframe::egui::{self, Id, Rect, Ui, pos2, vec2};

use super::level;
use super::look_parts::{self, Scale};
use super::made;
use super::nav;
use super::options::{self, Go};
use super::parts::{self, ROOM, scrolled};
use super::press;
use super::reach;
use super::sheet::Step;
use super::{Made, Page, Way};
use crate::buttons::choices::Choice;
use crate::buttons::controls::Shown;
use crate::buttons::edit_parts::place;
use crate::buttons::programs::Programs;
use crate::look::colors::{GREEN, SOFT, TEXT};
use crate::look::fonts;
use crate::look::key::{self, Button, Width};
use crate::macros::colour::SWATCHES;
use deck_host::macros::level::LevelOf;
use deck_host::macros::registry::MacroKind;

pub const TITLE: &str = "This is your button";
/// The title of "Choose a picture", the page that the last page opens.
pub const TITLE_PICTURES: &str = "Choose a picture";
const TITLE_SIZE: f32 = 27.0;
/// The room the X takes at the right of the title.
const TITLE_SIDE: f32 = 60.0;
const LINE_SIZE: f32 = 16.0;
/// From the line under the title to what is said about a web app.
const INSIDE_GAP: f32 = 4.0;
const LABEL_ABOVE: f32 = 16.0;
const LABEL_BELOW: f32 = 7.0;
const LABEL_LINE: f32 = 20.25;
const LABEL_SIZE: f32 = 15.0;
/// The colour of a failed try's words, and of the note of a save that failed.
const FAILED_WORDS: egui::Color32 = egui::Color32::from_rgb(0xFF, 0x7A, 0x66);
/// From the line under the title to the first label: 23px.
const FIELDS_TOP: f32 = 23.0;
const WORDS_LIFT: f32 = 6.0;
const ADD_WORDS: &str = "Add to my deck";
/// A button of the foot: 44px high.
const BUTTON_HEIGHT: f32 = 44.0;
/// Where the note of a button that could not be added starts, after Back.
const NOTE_LEFT: f32 = 132.0;

/// What the page says under its title: whether the button needs a name; for a
/// level, that a turn on the page is real, or when its program plays nothing,
/// when it starts to work. For "Two buttons" it says that the second one comes beside it.
fn line(made: &Made, also: Option<&Made>, says: Option<Shown>) -> String {
    // A Music tile has nothing to fill in: it is ready as it is.
    if made.choice == Choice::Music {
        return "It is ready. Just add it.".to_string();
    }
    if let Some(second) = also {
        return format!(
            "It is ready. \"{}\" is added right beside it.",
            second.form.label
        );
    }
    // One of a few: a press on an output changes the PC's sound at once.
    if made.form.few.is_some() {
        return "Tap one, it works already.".to_string();
    }
    // A button that has no name of its own (a wheel of keys) asks for one.
    if made.nameless {
        return "Give it a name you will know it by.".to_string();
    }
    if let Some(level) = made.form.level.as_ref() {
        if level.of == LevelOf::Program && says == Some(Shown::NotPlaying) {
            return level::starts_when(&made.form.label);
        }
        return level::last_line(level.how).to_string();
    }
    if made.nameless {
        "Give it a name you will know it by.".to_string()
    } else {
        "It is ready. Change it if you like, or just add it.".to_string()
    }
}

/// The title of the page: "This is your button", or "This is your wheel" or slider.
fn title(made: &Made) -> &'static str {
    if is_tile(made) {
        return "This is your tile";
    }
    match made.form.level.as_ref() {
        Some(level) => level::last_title(level.how),
        None => TITLE,
    }
}

/// Whether the made button is a tile that only shows (Music, AI limits): no picture,
/// no colour and no question.
fn is_tile(made: &Made) -> bool {
    matches!(
        made.form.kind,
        MacroKind::Music | MacroKind::Limits | MacroKind::Timer
    )
}

/// Shows the page: the title and its line above `ask`'s fields, which scroll
/// inside the space above `foot`, and "Add to my deck" at the bottom right of
/// `foot`. Returns what a press on it means.
pub fn show(ui: &mut Ui, ask: Rect, foot: Rect, way: &mut Way, programs: &mut Programs) -> Step {
    let Some(made) = way.made.clone() else {
        return Step::Stay;
    };
    if std::mem::take(&mut way.focus_add) {
        ui.ctx().memory_mut(|memory| memory.request_focus(add_id()));
    }
    let painter = ui.painter().clone();
    let title_words = painter.layout(
        title(&made).to_owned(),
        fonts::medium(TITLE_SIZE),
        TEXT,
        ask.width() - TITLE_SIDE,
    );
    let title_height = title_words.size().y;
    painter.galley(ask.left_top(), title_words, TEXT);
    let words = painter.layout(
        line(&made, way.also.as_ref(), way.level_says),
        fonts::text(LINE_SIZE),
        SOFT,
        ask.width() - TITLE_SIDE,
    );
    let words_top = ask.top() + title_height + WORDS_LIFT;
    let mut words_height = words.size().y;
    painter.galley(pos2(ask.left(), words_top), words, SOFT);
    if let Some(inside) = way.inside.as_ref().filter(|i| i.is_about(&made.form)) {
        let note = painter.layout(
            inside.words(),
            fonts::text(LINE_SIZE),
            SOFT,
            ask.width() - TITLE_SIDE,
        );
        let top = words_top + words_height + INSIDE_GAP;
        words_height += INSIDE_GAP + note.size().y;
        painter.galley(pos2(ask.left(), top), note, SOFT);
    }
    if options::is_for_one_program(made.choice, &made.form) {
        let note = parts::experimental_galley(&painter, ask.width() - TITLE_SIDE, LINE_SIZE);
        let top = words_top + words_height + INSIDE_GAP;
        words_height += INSIDE_GAP + note.size().y;
        painter.galley(pos2(ask.left(), top), note, SOFT);
    }
    let list = Rect::from_min_max(
        pos2(ask.left(), words_top + words_height + FIELDS_TOP),
        pos2(ask.right(), foot.top() - 8.0 - ROOM),
    );
    let mut step = Step::Stay;
    let mut go = None;
    // Enter in the name field adds the button. The field takes the key itself, so it is read before the field is drawn.
    let enter = ui.memory(|memory| memory.has_focus(look_parts::name_id()))
        && ui.input(|input| input.key_pressed(egui::Key::Enter));
    let tile = is_tile(&made);
    scrolled(ui, list, |ui| {
        // A Music tile has no fields; an AI limits tile has its name only.
        if made.choice != Choice::Music {
            label(ui, "Name", true);
            name(ui, way);
        }
        if tile {
            return Step::Stay;
        }
        label(ui, "Picture", false);
        if picture_row(ui, way) {
            step = Step::Forward(Page::Pictures);
        }
        label(ui, "Color", false);
        colour_row(ui, way);
        // A button with no options (a wheel of keys) has no "If you want" heading either.
        if !options::wishes_of_at(made.choice, &made.form, reach::now()).is_empty() {
            // "If you want" has 20px above it.
            ui.add_space(LABEL_ABOVE + 4.0);
            label(ui, "If you want", true);
        }
        if let Some(form) = way.made.as_mut().map(|m| &mut m.form) {
            go = options::show(
                ui,
                made.choice,
                form,
                "sheet",
                programs,
                "made",
                &mut way.name_edit,
            )
            .go;
        }
        Step::Stay
    });
    // An option that needs a page goes there, and comes back here.
    match go {
        Some(Go::Program(kind)) => step = Step::Forward(Page::ProgramOf(kind)),
        Some(Go::Watch) => step = Step::Watch,
        Some(Go::OffScript) => step = Step::Forward(Page::OffScript),
        Some(Go::Wheel) => step = Step::Forward(Page::WheelLeft(made.form.chord.clone())),
        // The wheel is switched off: the keys of turning right are the button again.
        Some(Go::Keys) => {
            if let Some(level) = made.form.level.as_ref() {
                let (choice, form) = press::keys_form(&level.right);
                way.choose(choice, *form);
            }
        }
        None => {}
    }
    let add = add_rect(ui, foot);
    if let Some(note) = &way.note {
        // Why the button was not added: beside Back, in the same line.
        let room = Rect::from_min_max(
            pos2(foot.left() + NOTE_LEFT, foot.top()),
            pos2(add.left() - 12.0, foot.bottom()),
        );
        let galley = painter.layout(
            note.clone(),
            fonts::text(LABEL_SIZE),
            FAILED_WORDS,
            room.width(),
        );
        painter.galley(
            room.left_top() + vec2(0.0, (BUTTON_HEIGHT - galley.size().y) / 2.0),
            galley,
            FAILED_WORDS,
        );
    }
    if (add_button(ui, add) || enter) && step == Step::Stay {
        step = Step::Add;
    }
    step
}

/// The id of "Add to my deck".
fn add_id() -> Id {
    Id::NULL.with("way-add")
}

/// A small heading of a field: 15px medium, soft, in a line 20.25px high (the
/// 15px at 1.35 line height), with 16px above it (none for the first on the page)
/// and 7px below it.
fn label(ui: &mut Ui, words: &str, first: bool) {
    if !first {
        ui.add_space(LABEL_ABOVE);
    }
    let (line, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), LABEL_LINE), egui::Sense::hover());
    ui.painter().text(
        pos2(line.left(), line.center().y),
        egui::Align2::LEFT_CENTER,
        words,
        fonts::medium(LABEL_SIZE),
        SOFT,
    );
    ui.add_space(LABEL_BELOW);
}

/// The name field of the made button. A nameless button's name is selected and
/// ready to be typed over, once.
fn name(ui: &mut Ui, way: &mut Way) {
    let focus = std::mem::take(&mut way.name_focus);
    let Some(current) = way.made.as_mut() else {
        return;
    };
    let id = look_parts::name_id();
    let (response, rect) =
        look_parts::name_box(ui, id, &mut current.form.label, look_parts::NAME_LENGTH);
    nav::register(ui.ctx(), id, rect);
    let name = current.form.label.clone();
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::TextInput, true, format!("Name, {name}"))
    });
    if focus {
        response.request_focus();
        if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id) {
            let end = current.form.label.chars().count();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(end),
                )));
            state.store(ui.ctx(), id);
        }
    }
}

/// The picture row of the made button. Returns true when "All pictures" is pressed.
fn picture_row(ui: &mut Ui, way: &mut Way) -> bool {
    let Some(made) = way.made.clone() else {
        return false;
    };
    let now = made::picture_of_form(&made.form).to_string();
    let row = look_parts::picture_row(
        ui,
        &look_parts::Pictures {
            now: &now,
            first: &made.base,
            choice: made.choice,
            colour: &made.form.colour,
            count: made::row_size(ui.available_width()),
            more: "All pictures",
        },
        Scale::Page,
    );
    if let (Some(name), Some(current)) = (row.picked, way.made.as_mut()) {
        current.form.icon = format!(":{name}");
    }
    row.all
}

/// The colours of the made button; the one it has is outlined. A colour chosen is
/// the colour of every button the way makes ("Two buttons").
fn colour_row(ui: &mut Ui, way: &mut Way) {
    let Some(now) = way.made.as_ref().map(|made| made.form.colour.clone()) else {
        return;
    };
    if let Some(index) = look_parts::colour_row(ui, &now, Scale::Page) {
        way.set_colour(SWATCHES[index]);
    }
}

/// The place of "Add to my deck": at the right of the foot, as wide as its words
/// with the padding of a button with a picture (16px each side, 20px picture, 8px gap).
fn add_rect(ui: &Ui, foot: Rect) -> Rect {
    let words = ui
        .painter()
        .layout_no_wrap(ADD_WORDS.to_owned(), fonts::medium(LABEL_SIZE), TEXT)
        .size()
        .x;
    let width = 2.0 * 16.0 + 20.0 + 8.0 + words;
    Rect::from_min_size(
        pos2(foot.right() - width, foot.top()),
        vec2(width, BUTTON_HEIGHT),
    )
}

/// "Add to my deck": the green lit button at the bottom right.
fn add_button(ui: &mut Ui, at: Rect) -> bool {
    let id = add_id();
    crate::buttons::way::nav::register(ui.ctx(), id, at);
    let button = Button {
        picture: Some("check"),
        lit: true,
        tint: GREEN,
        width: Width::Exact(at.width(), at.height()),
        ..Button::new(id, ADD_WORDS)
    };
    key::button(&mut place(ui, at), &button).acted
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buttons::choices::Choice;
    use crate::macros::model::MacroForm;

    /// The line under the title of "Two buttons" says the second one comes beside the first.
    /// A wheel of keys has no name of its own yet: its last page asks for one, and its name is selected in the field. A turn on this page presses nothing.
    #[test]
    fn a_wheel_of_keys_asks_for_a_name_as_a_button_without_one_does() {
        let wheel = Made::new(
            Choice::Level,
            crate::buttons::way::level::wheel_of_keys_form(vec!["ctrl".into()], vec!["alt".into()]),
        );
        assert!(wheel.nameless, "a wheel of keys needs a name");
        assert_eq!(
            line(&wheel, None, None),
            "Give it a name you will know it by."
        );
    }

    /// A level of this PC is not nameless: its line says it works already.
    #[test]
    fn a_level_of_this_pc_keeps_its_line_and_its_name() {
        let pc = Made::new(
            Choice::Level,
            crate::buttons::way::level::form_of(
                &crate::buttons::way::level::kind_pick(deck_host::macros::level::LevelOf::Pc),
                deck_host::macros::level::LevelHow::Wheel,
            ),
        );
        assert!(!pc.nameless);
        assert_eq!(line(&pc, None, None), "Turn it, it works already.");
    }

    #[test]
    fn the_line_of_two_buttons_says_the_second_one_is_added_beside_it() {
        let louder = Made::new(
            Choice::Volume,
            MacroForm {
                label: "Louder".into(),
                ..MacroForm::default()
            },
        );
        let quieter = Made::new(
            Choice::Volume,
            MacroForm {
                label: "Quieter".into(),
                ..MacroForm::default()
            },
        );
        assert_eq!(
            line(&louder, Some(&quieter), None),
            "It is ready. \"Quieter\" is added right beside it."
        );
        assert_eq!(
            line(&louder, None, None),
            "It is ready. Change it if you like, or just add it."
        );
    }
}
