//! The levels of the way on the screen: what this PC offers is on its page and
//! nothing else, a wheel is made and stored only when added, "Two buttons" adds two
//! ordinary buttons with one Undo for both, and the column changes a wheel to a
//! slider and keeps everything else. The programs and the PC's levels are the
//! invented ones of the test screen.

use super::*;
use crate::buttons::way::reach::{Reach, answer_for_this_test};
use deck_host::levels::Offers;

const DECK: &[(&str, &str)] = &[("aa", "One"), ("bb", "One"), ("xx", "Two"), ("yy", "Three")];
const PC_TITLE: &str = "What should your PC do?";
const USE_TITLE: &str = "How do you want to use it?";
const LAST_TITLE: &str = "This is your button";

/// This PC offers the given levels, and keys and a mic of one program.
fn offering(levels: Offers) {
    answer_for_this_test(Reach {
        keys: true,
        mic: true,
        levels,
    });
}

fn all_levels() -> Offers {
    Offers {
        pc: true,
        mic: true,
        program: true,
        light: true,
        keys: false,
        few: false,
    }
}

fn open_sound(screen: &mut Screen) {
    screen.press(Key::N);
    screen.settle();
    screen.click_on("Sound and mic");
    screen.settle();
}

/// The first word that reads `text` on the screen, and whether it is there at all.
fn shows(screen: &Screen, text: &str) -> bool {
    screen.find(text).is_some()
}

/// The sound page offers the levels this PC offers, under "Louder and quieter"; the
/// keys "Louder" and "Quieter" are found by typing, not on the page.
#[test]
fn the_sound_page_has_only_the_levels_this_pc_offers() {
    offering(all_levels());
    let mut screen = Screen::with(DECK);
    open_sound(&mut screen);
    assert!(shows(&screen, "Louder and quieter"), "{:?}", screen.shown());
    assert!(shows(&screen, "Volume of the PC"), "{:?}", screen.shown());
    assert!(
        shows(&screen, "Volume of one program"),
        "{:?}",
        screen.shown()
    );
    assert!(shows(&screen, "How loud my mic is"), "{:?}", screen.shown());
    assert!(
        !shows(&screen, "Speakers or headset"),
        "its task comes later"
    );
}

#[test]
fn a_level_this_pc_does_not_offer_is_not_on_the_sound_page_and_its_heading_goes_with_it() {
    offering(Offers {
        mic: true,
        ..Offers::default()
    });
    let mut screen = Screen::with(DECK);
    open_sound(&mut screen);
    assert!(!shows(&screen, "Volume of the PC"), "{:?}", screen.shown());
    assert!(
        !shows(&screen, "Volume of one program"),
        "{:?}",
        screen.shown()
    );
    assert!(
        shows(&screen, "Louder and quieter"),
        "the mic is a tile: its heading stays"
    );
    assert!(shows(&screen, "How loud my mic is"), "{:?}", screen.shown());
}

/// "Control this PC" has the brightness only where this PC offers it.
#[test]
fn the_brightness_is_a_card_of_control_this_pc_only_where_offered() {
    offering(Offers {
        light: true,
        ..Offers::default()
    });
    let mut screen = Screen::with(DECK);
    // tall enough for every card of the page: the brightness is the last one
    screen.size = eframe::egui::vec2(1200.0, 1000.0);
    screen.press(Key::N);
    screen.settle();
    screen.click_on("Control this PC");
    screen.settle();
    assert!(shows(&screen, PC_TITLE), "{:?}", screen.shown());
    assert!(
        shows(&screen, "Brightness of the screen"),
        "{:?}",
        screen.shown()
    );
    offering(Offers::default());
    let mut screen = Screen::with(DECK);
    screen.press(Key::N);
    screen.settle();
    screen.click_on("Control this PC");
    screen.settle();
    assert!(
        !shows(&screen, "Brightness of the screen"),
        "{:?}",
        screen.shown()
    );
}

/// A wheel of the PC's volume is made on "How do you want to use it?", and it is
/// stored only when "Add to my deck" is pressed.
#[test]
fn a_wheel_of_the_pc_volume_is_stored_as_a_level_only_when_added() {
    offering(all_levels());
    let mut screen = Screen::with(DECK);
    let before = file(&screen);
    open_sound(&mut screen);
    screen.click_on("Volume of the PC");
    screen.settle();
    assert!(shows(&screen, USE_TITLE), "{:?}", screen.shown());
    assert_eq!(file(&screen), before, "nothing is stored before the choice");
    screen.click_on("Wheel");
    screen.settle();
    assert!(shows(&screen, "This is your wheel"), "{:?}", screen.shown());
    assert!(
        shows(&screen, "Turn it, it works already."),
        "{:?}",
        screen.shown()
    );
    assert!(
        !shows(&screen, "Ask me first"),
        "a level is not asked first"
    );
    assert!(!shows(&screen, "Try it"), "a level has no Try it");
    assert_eq!(
        file(&screen),
        before,
        "nothing is stored on the last page either"
    );
    screen.click_on("Add to my deck");
    screen.settle();
    let text = file(&screen);
    assert!(text.contains("kind = \"level\""), "{text}");
    assert!(text.contains("of = \"pc\""), "{text}");
    assert!(text.contains("how = \"wheel\""), "{text}");
}

/// "Two buttons" makes two ordinary buttons, side by side, and one Undo takes both away.
#[test]
fn two_buttons_are_two_ordinary_buttons_side_by_side_and_one_undo_takes_both_away() {
    offering(all_levels());
    let mut screen = Screen::with(DECK);
    let before = file(&screen);
    open_sound(&mut screen);
    screen.click_on("Volume of the PC");
    screen.settle();
    screen.click_on("Two buttons");
    screen.settle();
    assert!(shows(&screen, LAST_TITLE), "{:?}", screen.shown());
    screen.click_on("Add to my deck");
    screen.settle();
    let text = file(&screen);
    let up = text.find("volume_up").expect("louder is stored");
    let down = text.find("volume_down").expect("quieter is stored");
    assert!(up < down, "louder comes first, quieter beside it: {text}");
    assert!(
        !text.contains("kind = \"level\""),
        "ordinary buttons only: {text}"
    );
    screen.click_on("Undo");
    screen.settle();
    let after = file(&screen);
    assert!(
        !after.contains("volume_up") && !after.contains("volume_down"),
        "{after}"
    );
    // The file is written with a header when it is saved: the buttons are what is compared.
    let buttons = |text: &str| {
        text.split("[[macros]]")
            .skip(1)
            .map(|block| block.trim().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        buttons(&after),
        buttons(&before),
        "one Undo takes both away and nothing else changes"
    );
}

/// The column of a stored wheel: "How you use it" changes it to a slider, and
/// nothing else of the button changes.
#[test]
fn changing_a_wheel_to_a_slider_in_the_column_keeps_everything_else() {
    offering(all_levels());
    let toml = "[[macros]]\nid = \"vol\"\nlabel = \"My volume\"\ngroup = \"Buttons\"\ncolor = \"#00C2D1\"\nicon = \":speaker-high\"\nkind = \"level\"\n\n[macros.level]\nof = \"pc\"\nhow = \"wheel\"\n";
    let mut screen = written(toml);
    screen.click_on("My volume");
    screen.settle();
    assert!(shows(&screen, "How you use it"), "{:?}", screen.shown());
    screen.click_on("Slider");
    screen.settle();
    let text = file(&screen);
    assert!(text.contains("how = \"slider\""), "{text}");
    assert!(
        text.contains("label = \"My volume\""),
        "the name stays: {text}"
    );
    assert!(
        text.contains("color = \"#00C2D1\""),
        "the colour stays: {text}"
    );
    assert!(text.contains("of = \"pc\""), "what it sets stays: {text}");
}

/// Volume of one program asks its program first, and nothing is chosen for the person.
#[test]
fn a_volume_of_one_program_asks_which_program_and_stores_nothing_before() {
    offering(all_levels());
    let mut screen = Screen::with(DECK);
    let before = file(&screen);
    open_sound(&mut screen);
    screen.click_on("Volume of one program");
    screen.settle();
    assert!(shows(&screen, "Which program?"), "{:?}", screen.shown());
    assert_eq!(file(&screen), before, "no program is chosen for the person");
    screen.click_last_on("Calculator");
    screen.settle();
    assert!(shows(&screen, USE_TITLE), "{:?}", screen.shown());
    screen.click_on("Slider");
    screen.settle();
    assert!(
        shows(&screen, "This is your slider"),
        "{:?}",
        screen.shown()
    );
    screen.click_on("Add to my deck");
    screen.settle();
    let text = file(&screen);
    assert!(text.contains("of = \"program\""), "{text}");
    assert!(
        text.contains("command = \"calc\""),
        "its program is kept: {text}"
    );
}

/// "Volume of ..." for a program found by its name, from the search.
#[test]
fn typing_a_program_name_finds_its_volume() {
    offering(all_levels());
    let mut screen = Screen::with(DECK);
    screen.press(Key::N);
    screen.settle();
    screen.type_text("Calculator");
    screen.settle();
    assert!(
        shows(&screen, "Volume of Calculator"),
        "{:?}",
        screen.shown()
    );
}

/// A wheel and an ordinary button of one deck: a wheel dropped on another deck's
/// tab leaves the window on its deck, and the column shows the button that took
/// its place, as it does for an ordinary button.
#[test]
fn a_wheel_dropped_on_another_tab_is_no_longer_in_the_column() {
    let toml = "[[macros]]\nid = \"vol\"\nlabel = \"My volume\"\ngroup = \"One\"\ncolor = \"#00C2D1\"\nicon = \":speaker-high\"\nkind = \"level\"\n\n[macros.level]\nof = \"pc\"\nhow = \"wheel\"\n\n[[macros]]\nid = \"bb\"\nlabel = \"Calc\"\ngroup = \"One\"\ncommand = \"calc\"\n\n[[macros]]\nid = \"xx\"\nlabel = \"Other\"\ngroup = \"Two\"\ncommand = \"calc\"\n";
    let mut screen = written(toml);
    screen.click_on("My volume");
    screen.settle();
    assert_eq!(screen.chosen(), Some("vol"), "the wheel is chosen");
    let (from, to) = (screen.at("My volume"), screen.at("Two"));
    screen.drag_to(from, to);
    screen.drop_at(to);
    screen.settle();
    assert_eq!(screen.open(), "One", "the window stays on its deck");
    assert_eq!(
        screen.chosen(),
        Some("bb"),
        "the button that took its place is chosen"
    );
    assert_eq!(
        screen.view.edit.form.label, "Calc",
        "the column holds the button that is chosen now, not the one dropped"
    );
}
