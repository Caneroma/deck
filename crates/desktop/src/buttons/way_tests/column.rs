//! The column of a chosen button, frame by frame: what a rename, a picture, a
//! colour and "Start it with something" store, and what they leave as it was.

use super::*;
use crate::buttons::show_once::Looks;
use eframe::egui::Rect;
use std::sync::mpsc::channel;

/// A program button with the settings the window cannot show, as the file writes them.
const PROGRAM: &str = "[[macros]]\nid = \"sum\"\nlabel = \"Sum\"\ngroup = \"Buttons\"\ncommand = \"calculator\"\nargs = [\"--x\"]\ndescription = \"Opens the sums\"\ncwd = \"/work\"\ntimeout_secs = 30\nenv = { A = \"1\" }\n";

/// The centre of the first drawn word that reads `text` in the column.
fn column_at(screen: &Screen, text: &str) -> Option<(egui::Pos2, Rect)> {
    screen
        .words
        .iter()
        .filter(|(words, rect)| words == text && rect.center().x > COLUMN)
        .map(|(_, rect)| (rect.center(), *rect))
        .min_by(|a, b| a.0.y.partial_cmp(&b.0.y).expect("real"))
}

/// Clicks the first word in the column that reads `text`, at its centre.
fn click_column(screen: &mut Screen, text: &str) {
    let (at, _) = column_at(screen, text)
        .unwrap_or_else(|| panic!("{text:?} is not in the column: {:?}", screen.shown()));
    screen.click(at);
    screen.settle();
}

#[test]
fn renaming_a_button_keeps_its_arguments_and_the_settings_the_window_cannot_show() {
    let mut screen = written(PROGRAM);
    screen.click_on("Sum");
    screen.settle();
    click_column(&mut screen, "Sum");
    screen.press(Key::End);
    for _ in 0..8 {
        screen.press(Key::Backspace);
    }
    screen.type_text("Totals");
    screen.settle();
    let text = file(&screen);
    assert!(
        text.contains("label = \"Totals\""),
        "the name is the new one: {text}"
    );
    assert!(
        text.contains("args = [\"--x\"]"),
        "the arguments stay: {text}"
    );
    assert!(text.contains("description = \"Opens the sums\""), "{text}");
    assert!(text.contains("cwd = \"/work\""), "{text}");
    assert!(text.contains("timeout_secs = 30"), "{text}");
    assert!(text.contains("A = \"1\""), "{text}");
}

#[test]
fn a_picture_chosen_in_the_column_keeps_the_settings_the_window_cannot_show() {
    let mut screen = written(PROGRAM);
    screen.click_on("Sum");
    screen.settle();
    click_column(&mut screen, "More");
    screen.type_text("heart");
    screen.press(Key::Enter);
    screen.settle();
    let text = file(&screen);
    assert!(
        text.contains("heart"),
        "the picture is the one chosen: {text}"
    );
    assert!(text.contains("description = \"Opens the sums\""), "{text}");
    assert!(text.contains("cwd = \"/work\""), "{text}");
}

#[test]
fn a_colour_chosen_in_the_column_is_stored_and_the_rest_stays() {
    let mut screen = written(PROGRAM);
    let before = file(&screen);
    screen.click_on("Sum");
    screen.settle();
    let (label, _) = column_at(&screen, "Color").expect("the colour label");
    // The swatches stand in a row under the label, 43px apart, the first under its left edge.
    screen.click(egui::pos2(label.x + 17.0 + 43.0, label.y + 36.0));
    screen.settle();
    let text = file(&screen);
    assert_ne!(text, before, "the colour changed the file");
    assert!(text.contains("description = \"Opens the sums\""), "{text}");
    assert!(text.contains("cwd = \"/work\""), "{text}");
}

#[test]
fn a_name_takes_only_as_many_letters_as_a_button_can_have() {
    let mut screen = written(PROGRAM);
    screen.click_on("Sum");
    screen.settle();
    click_column(&mut screen, "Sum");
    screen.press(Key::End);
    for _ in 0..8 {
        screen.press(Key::Backspace);
    }
    screen.type_text(&"n".repeat(60));
    screen.settle();
    let limit = crate::macros::model::MAX_LABEL_CHARS;
    let text = file(&screen);
    assert!(
        text.contains(&format!("label = \"{}\"", "n".repeat(limit))),
        "{limit} letters are kept: {text}"
    );
}

const SOUND_TITLE: &str = "What should it do?";

/// Scrolls the sheet's page down, to the groups below the fold.
fn scroll_sheet_down(screen: &mut Screen) {
    screen.move_to(egui::pos2(800.0, 420.0));
    screen.frame(vec![egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -4000.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    }]);
    screen.settle();
}

#[test]
fn louder_and_quieter_and_mic_are_chosen_on_the_sound_page_for_a_new_button() {
    // The mic is a tile of "Sound and mic"; Louder and Quieter are not on that page
    // (they are not shown there), so they are found by typing.
    for (tile, stored_kind) in [("Louder", "volume_up"), ("Quieter", "volume_down")] {
        let mut screen = Screen::with(&[("aa", "One")]);
        screen.press(Key::N);
        screen.settle();
        screen.type_text(tile);
        screen.settle();
        // The typed words are shown in the field too: the result is the last one with this name.
        screen.click_last_on(tile);
        screen.settle();
        assert!(
            screen.find("This is your button").is_some(),
            "{tile}: {:?}",
            screen.shown()
        );
        screen.click_on("Add to my deck");
        screen.settle();
        let text = file(&screen);
        assert!(
            text.contains(stored_kind),
            "{tile} is stored as {stored_kind}: {text}"
        );
    }
    let mut screen = Screen::with(&[("aa", "One")]);
    screen.press(Key::N);
    screen.settle();
    screen.click_on("Sound and mic");
    screen.settle();
    assert!(screen.find(SOUND_TITLE).is_some(), "{:?}", screen.shown());
    scroll_sheet_down(&mut screen);
    screen.click_on("Mute my mic");
    screen.settle();
    assert!(
        screen.find("This is your button").is_some(),
        "{:?}",
        screen.shown()
    );
    screen.click_on("Add to my deck");
    screen.settle();
    let text = file(&screen);
    assert!(
        text.contains("kind = \"mic\""),
        "Mute my mic is stored as a mic: {text}"
    );
}

#[test]
fn changing_a_sound_button_marks_its_own_tile_now_on_the_sound_page() {
    let toml = "[[macros]]\nid = \"mic\"\nlabel = \"Mic\"\ngroup = \"Buttons\"\nkind = \"mic\"\n";
    let mut screen = written(toml);
    screen.click_on("Mic");
    screen.click_on("Change");
    screen.settle();
    assert!(screen.find(SOUND_TITLE).is_some(), "{:?}", screen.shown());
    scroll_sheet_down(&mut screen);
    assert!(
        screen.find("Now").is_some(),
        "the mic is marked Now: {:?}",
        screen.shown()
    );
}

#[test]
fn try_on_a_program_that_is_not_installed_says_so_and_why() {
    let toml = "[[macros]]\nid = \"gone\"\nlabel = \"Gone\"\ngroup = \"Buttons\"\ncommand = \"/no/such/drawerdeck-program\"\nargs = []\n";
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let mut screen = written(toml);
    screen.runtime = Some(runtime.handle().clone());
    screen.click_on("Gone");
    screen.settle();
    screen.click_on("Try it");
    for _ in 0..60 {
        screen.frame(Vec::new());
        if screen.find("Not installed on this PC.").is_some() {
            break;
        }
    }
    assert!(
        screen.find("Not installed on this PC.").is_some(),
        "the outcome says why: {:?}",
        screen.shown()
    );
}

#[test]
fn a_new_button_at_the_end_of_a_full_deck_is_scrolled_into_sight_and_chosen() {
    let names: Vec<String> = (0..30).map(|n| format!("b{n:02}")).collect();
    let buttons: Vec<(&str, &str)> = names
        .iter()
        .map(|name| (name.as_str(), "Buttons"))
        .collect();
    let mut screen = Screen::with(&buttons);
    screen.press(Key::N);
    screen.settle();
    screen.click_on("Open something");
    screen.settle();
    screen.type_text("calculator");
    screen.press(Key::Enter);
    screen.settle();
    screen.click_on("Add to my deck");
    screen.settle();
    let added = screen.ids().last().cloned().expect("a button was added");
    assert_eq!(
        screen.chosen(),
        Some(added.as_str()),
        "the new button is chosen"
    );
    let drawn = screen.words.iter().any(|(words, rect)| {
        words == "Calculator"
            && rect.center().x < COLUMN
            && screen.view.chosen.is_some()
            && rect.center().y > 0.0
    });
    assert!(
        drawn,
        "the new button is in sight on the deck: {:?}",
        screen.shown()
    );
}

#[test]
fn a_script_changed_on_another_device_while_the_column_is_open_is_shown_as_it_is_now() {
    let before = "[[macros]]\nid = \"run\"\nlabel = \"Run\"\ngroup = \"Buttons\"\nkind = \"script\"\ninterpreter = \"sh\"\nscript = \"echo one\"\n";
    let after = before.replace("echo one", "echo two");
    let mut screen = written(before);
    screen.click_on("Run");
    screen.settle();
    assert_eq!(screen.view.edit.form.script, "echo one");
    // Another device stores the change; the file and the registry are read again.
    std::fs::write(&screen.path, &after).expect("written");
    let registry = deck_host::macros::MacroRegistry::from_toml(&after).expect("valid buttons");
    screen.handles.service.replace_registry(registry);
    screen.settle();
    assert_eq!(
        screen.view.edit.form.script, "echo two",
        "the column shows the script as it is now"
    );
}

/// Watches a press from the column's "Show it once" row until "Found it", and makes the switch with "Good".
fn show_it_once_from_the_option(screen: &mut Screen, label: &str, heard_name: &str) {
    let (looks, rx) = channel();
    screen.view.test_looks = Some(Looks::from_channel(rx));
    screen.click_on(label);
    screen.settle();
    scroll_the_column_down(screen);
    screen.click_named("Show on and off", eframe::egui::Role::Switch);
    screen.settle();
    assert!(
        screen.find("Turn it on now").is_some(),
        "the watch starts: {:?}",
        screen.shown()
    );
    send(screen, &looks, vec![quiet()]);
    send(screen, &looks, vec![heard(heard_name); 5]);
    send(screen, &looks, vec![quiet(); 4]);
    screen.settle();
    assert!(screen.find("Found it").is_some(), "{:?}", screen.shown());
    screen.click_on("Good");
    screen.settle();
    assert!(screen.view.way.is_none(), "the sheet closes");
}

#[test]
fn show_on_and_off_on_a_keys_button_stores_the_way_that_was_found() {
    let toml = "[[macros]]\nid = \"keys\"\nlabel = \"Keys\"\ngroup = \"Buttons\"\nkind = \"hotkey\"\nkeys = [\"ctrl\", \"k\"]\n";
    let mut screen = written(toml);
    show_it_once_from_the_option(&mut screen, "Keys", "Music player");
    let text = file(&screen);
    assert!(
        text.contains("when"),
        "the way the switch knows it is on is stored: {text}"
    );
    assert!(
        text.contains("keys = [\"ctrl\", \"k\"]"),
        "its keys stay the press: {text}"
    );
}

#[test]
fn show_on_and_off_on_a_program_button_stores_the_way_that_was_found() {
    let mut screen = written(PROGRAM);
    show_it_once_from_the_option(&mut screen, "Sum", "Music player");
    let text = file(&screen);
    assert!(
        text.contains("when"),
        "the way the switch knows it is on is stored: {text}"
    );
    assert!(
        text.contains("command = \"calculator\""),
        "the program stays its press: {text}"
    );
}

#[test]
fn when_the_button_being_changed_is_deleted_elsewhere_the_sheet_closes_and_the_keyboard_goes_to_the_deck()
 {
    let both = "[[macros]]\nid = \"sum\"\nlabel = \"Sum\"\ngroup = \"Buttons\"\ncommand = \"calculator\"\nargs = []\n[[macros]]\nid = \"shop\"\nlabel = \"Shop\"\ngroup = \"Buttons\"\nkind = \"url\"\nurl = \"https://shop.example\"\n";
    let only_shop = both
        .split("[[macros]]")
        .filter(|part| part.contains("id = \"shop\""))
        .map(|part| format!("[[macros]]{part}"))
        .collect::<String>();
    let mut screen = written(both);
    screen.click_on("Sum");
    screen.settle();
    screen.click_on("Change");
    screen.settle();
    assert!(screen.view.way.is_some(), "the sheet is open");
    // Another device deletes the button while its sheet is open.
    std::fs::write(&screen.path, &only_shop).expect("written");
    let registry = deck_host::macros::MacroRegistry::from_toml(&only_shop).expect("valid buttons");
    screen.handles.service.replace_registry(registry);
    screen.settle();
    assert!(screen.view.way.is_none(), "the sheet closes");
    let open = screen.view.open.clone().expect("a deck is open");
    assert_eq!(
        screen.ctx.memory(|memory| memory.focused()),
        Some(crate::buttons::tabs::tab_id(&open)),
        "the keyboard is on the open deck's tab"
    );
}

#[test]
fn the_sheet_is_named_for_a_screen_reader_by_the_question_it_shows() {
    let mut screen = Screen::with(&[("aa", "One")]);
    screen.press(Key::N);
    screen.settle();
    assert!(
        screen
            .names
            .iter()
            .any(|(name, role)| name == "What should your button do?"
                && *role == eframe::egui::Role::Dialog),
        "the sheet is a dialog named by its question: {:?}",
        screen.names
    );
    screen.click_on("Open something");
    screen.settle();
    assert!(
        screen
            .names
            .iter()
            .any(|(name, _)| name == "What should it open?"),
        "the next question names it: {:?}",
        screen.names
    );
}

#[test]
fn start_it_with_something_stores_what_is_typed_and_clears_it_when_switched_off() {
    let mut screen = written(
        "[[macros]]\nid = \"sum\"\nlabel = \"Sum\"\ngroup = \"Buttons\"\ncommand = \"calculator\"\nargs = []\n",
    );
    screen.click_on("Sum");
    screen.settle();
    // The switch and its field are at the foot of the column: it is scrolled to them, as a person does.
    scroll_the_column_down(&mut screen);
    screen.click_named("Start it with something", eframe::egui::Role::Switch);
    scroll_the_column_down(&mut screen);
    screen.click_named("Start it with", eframe::egui::Role::TextInput);
    screen.type_text("--fullscreen");
    screen.settle();
    assert!(
        file(&screen).contains("--fullscreen"),
        "what is typed is stored: {}",
        file(&screen)
    );
    scroll_the_column_down(&mut screen);
    screen.click_named("Start it with something", eframe::egui::Role::Switch);
    screen.settle();
    assert!(
        !file(&screen).contains("--fullscreen"),
        "switched off, what it would start with is taken away: {}",
        file(&screen)
    );
    assert!(
        !screen
            .names
            .iter()
            .any(|(name, role)| name == "Start it with" && *role == eframe::egui::Role::TextInput),
        "the field is gone with its text: {:?}",
        screen.names
    );
    screen.click_named("Start it with something", eframe::egui::Role::Switch);
    screen.settle();
    assert!(
        screen
            .names
            .iter()
            .any(|(name, role)| name == "Start it with" && *role == eframe::egui::Role::TextInput),
        "switched on again, the field is empty and there: {:?}",
        screen.names
    );
}

/// Switching "Only in one program" on in the column only asks which program: the
/// file is not written until a program is chosen, and Esc leaves the option off.
#[test]
fn switching_a_mic_program_option_on_asks_and_stores_nothing_before_the_choice() {
    crate::buttons::way::reach::answer_for_this_test(crate::buttons::way::reach::Reach {
        keys: true,
        mic: true,
        levels: crate::buttons::way::reach::NOT_OFFERED,
    });
    let mut screen =
        written("[[macros]]\nid = \"mic\"\nlabel = \"Mic\"\ngroup = \"Buttons\"\nkind = \"mic\"\n");
    // The column has a Size row above, so it is taller: the window is too, so that the switch is in view.
    screen.size = eframe::egui::vec2(1200.0, 1000.0);
    screen.settle();
    let before = file(&screen);
    screen.click_on("Mic");
    screen.settle();
    screen.click_on("Only in one program");
    screen.settle();
    assert!(
        matches!(
            screen.view.way.as_ref().map(|way| way.page().clone()),
            Some(crate::buttons::way::Page::ProgramOf(_))
        ),
        "the program is asked for: {:?}",
        screen.shown()
    );
    assert_eq!(file(&screen), before, "nothing is stored before the choice");
    screen.press(egui::Key::Escape);
    screen.settle();
    assert!(screen.view.way.is_none(), "Esc closes the question");
    assert_eq!(file(&screen), before, "and the option stays off");
}

/// Choosing the program on the question stores it at once, as a change does.
#[test]
fn choosing_the_program_for_a_mic_option_in_the_column_stores_it() {
    crate::buttons::way::reach::answer_for_this_test(crate::buttons::way::reach::Reach {
        keys: true,
        mic: true,
        levels: crate::buttons::way::reach::NOT_OFFERED,
    });
    let mut screen =
        written("[[macros]]\nid = \"mic\"\nlabel = \"Mic\"\ngroup = \"Buttons\"\nkind = \"mic\"\n");
    // The column has a Size row above, so it is taller: the window is too, so that the switch is in view.
    screen.size = eframe::egui::vec2(1200.0, 1000.0);
    screen.settle();
    screen.click_on("Mic");
    screen.settle();
    screen.click_on("Only in one program");
    screen.settle();
    screen.click_on("Browser");
    screen.settle();
    assert!(
        file(&screen).contains("[macros.of]"),
        "the mic is now the program's: {}",
        file(&screen)
    );
    assert!(
        screen.view.way.is_none(),
        "the question closes once a program is chosen"
    );
}

/// A stored mic of one program is open in the column, and a new button is made on
/// top of it: both show "Change" on the program's option at once. Each has its own
/// id, so the window does not draw one id on two layers (egui's debug check).
#[test]
fn the_column_and_the_sheet_can_both_show_the_program_change_at_once() {
    crate::buttons::way::reach::answer_for_this_test(crate::buttons::way::reach::Reach {
        keys: true,
        mic: true,
        levels: crate::buttons::way::reach::NOT_OFFERED,
    });
    let mut screen = written(
        "[[macros]]\nid = \"mic\"\nlabel = \"Mic\"\ngroup = \"Buttons\"\nkind = \"mic\"\n[macros.of]\ncommand = \"calculator\"\n",
    );
    screen.click_on("Mic");
    screen.settle();
    screen.press(egui::Key::N);
    screen.settle();
    screen.type_text("browser");
    screen.settle();
    screen.click_on("Mute my mic in Browser");
    screen.settle();
    assert!(
        screen.view.way.is_some(),
        "the sheet is open on its last page over the column: {:?}",
        screen.shown()
    );
}

/// In the narrow column each side of "Everywhere" / "Only in one program" is as
/// wide as its words need: they stay inside their pill with room on both sides.
#[test]
fn the_words_of_a_two_sided_switch_stay_inside_their_pills_in_the_column() {
    let mut levels = crate::buttons::way::reach::NOT_OFFERED;
    levels.keys = true;
    crate::buttons::way::reach::answer_for_this_test(crate::buttons::way::reach::Reach {
        keys: true,
        mic: true,
        levels,
    });
    let mut screen =
        written("[[macros]]\nid = \"mic\"\nlabel = \"Mic\"\ngroup = \"Buttons\"\nkind = \"mic\"\n");
    // The column has a Size row above, so it is taller: the window is too, so that the switch is in view.
    screen.size = eframe::egui::vec2(1200.0, 1000.0);
    screen.settle();
    screen.click_on("Mic");
    screen.settle();
    scroll_the_column_down(&mut screen);
    for side in ["Everywhere", "Only in one program"] {
        let pill = screen
            .boxes
            .iter()
            .find(|(name, _, _)| name == side)
            .map(|(_, _, at)| *at)
            .unwrap_or_else(|| panic!("{side}: {:?}", screen.names));
        let words = screen
            .words
            .iter()
            .find(|(words, at)| words == side && pill.y_range().contains(at.center().y))
            .map(|(_, at)| *at)
            .expect("painted");
        assert!(
            words.left() - pill.left() >= 8.0 && pill.right() - words.right() >= 8.0,
            "{side}: {words:?} in {pill:?}"
        );
    }
}
