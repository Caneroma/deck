//! "Size" in the column of a chosen button: the choices it has, what a press
//! writes at once, and the keyboard that chooses among them.

use eframe::egui::{Key, Role};

use super::model::Item;
use super::screen_tests::*;

const DECK: &[(&str, &str)] = &[("aa", "One"), ("bb", "One"), ("xx", "Two")];

/// Chooses the button `id`, as Enter or a click on it does, without the deck's own press.
fn choose(screen: &mut Screen, id: &str) {
    screen.view.chosen = Some(Item::Stored(id.to_string()));
    screen.settle();
}

#[test]
fn a_button_with_one_size_has_no_size_row() {
    let text = r#"
[[macros]]
id = "vol"
label = "Volume"
group = "One"
kind = "level"
[macros.level]
of = "pc"
how = "wheel"
"#;
    let mut screen = Screen::with_text(text);
    choose(&mut screen, "vol");
    assert!(screen.find("Size").is_none(), "{:?}", screen.shown());
}

#[test]
fn a_chosen_button_shows_size_with_a_choice_for_each_of_its_sizes() {
    let mut screen = Screen::with(DECK);
    choose(&mut screen, "aa");
    assert!(screen.find("Size").is_some(), "{:?}", screen.shown());
    for words in ["1 x 1", "2 x 1", "2 x 2"] {
        assert!(
            screen.find(words).is_some(),
            "{words}: {:?}",
            screen.shown()
        );
        let name = format!("Size, {words}");
        assert!(
            screen
                .names
                .iter()
                .any(|(label, role)| *label == name && *role == Role::RadioButton),
            "{name} is named for a screen reader: {:?}",
            screen.names
        );
    }
}

#[test]
fn pressing_a_size_writes_it_at_once_and_only_what_is_in_its_way_moves() {
    let mut screen = Screen::with(DECK);
    choose(&mut screen, "aa");
    screen.click_named("Size, 2 x 2", Role::RadioButton);
    assert_eq!(screen.size_of("aa"), Some((2, 2)), "written in the file");
    assert_eq!(
        screen.place_of("aa"),
        Some((0, 0)),
        "the big button keeps its place"
    );
    assert_eq!(
        screen.place_of("bb"),
        Some((0, 2)),
        "the one in its way moves"
    );
    assert_eq!(screen.place_of("xx"), None, "another deck is left alone");
    assert_eq!(screen.chosen(), Some("aa"));
}

#[test]
fn tab_reaches_the_sizes_and_the_arrows_choose_one() {
    let mut screen = Screen::with(DECK);
    choose(&mut screen, "aa");
    // Tab passes over the tiles on the way, and the one it reaches is chosen: its sizes are the ones shown.
    screen.tab_to_within("Size, 1 x 1", 40);
    let id = screen.chosen().expect("a button is chosen").to_string();
    screen.press(Key::ArrowRight);
    assert_eq!(screen.size_of(&id), Some((2, 1)), "one step to the right");
    screen.press(Key::ArrowRight);
    assert_eq!(screen.size_of(&id), Some((2, 2)));
    screen.press(Key::ArrowRight);
    assert_eq!(screen.size_of(&id), Some((2, 2)), "the last one stays");
    screen.press(Key::ArrowLeft);
    screen.press(Key::ArrowLeft);
    assert_eq!(
        screen.size_of(&id),
        None,
        "back to the normal size, which is not written"
    );
}

#[test]
fn a_save_of_the_fields_keeps_the_size_a_press_wrote() {
    let mut screen = Screen::with(DECK);
    choose(&mut screen, "aa");
    screen.click_named("Size, 2 x 2", Role::RadioButton);
    // The column still holds the place it opened with; its save must not bring that back.
    screen.view.edit.form.label = "Renamed".to_string();
    screen.view.edit.dirty_at = Some(0.0);
    let snap = super::Snapshot::read(&screen.handles, 0.0);
    screen
        .view
        .flush_before_leaving(&screen.handles.store, &snap);
    assert_eq!(screen.label_of("aa"), "Renamed");
    assert_eq!(screen.size_of("aa"), Some((2, 2)));
    assert_eq!(screen.place_of("aa"), Some((0, 0)));
}

#[test]
fn trying_a_size_and_going_back_leaves_the_deck_as_it_was() {
    let mut screen = Screen::with(DECK);
    choose(&mut screen, "aa");
    screen.click_named("Size, 2 x 2", Role::RadioButton);
    assert_eq!(
        screen.place_of("bb"),
        Some((0, 2)),
        "bb is in the way and moves"
    );
    screen.click_named("Size, 1 x 1", Role::RadioButton);
    assert_eq!(screen.size_of("aa"), None, "back to the normal size");
    assert_eq!(screen.place_of("aa"), Some((0, 0)));
    assert_eq!(screen.place_of("bb"), Some((0, 1)), "bb is where it was");
    assert_eq!(screen.place_of("xx"), None, "another deck is left alone");
}

#[test]
fn choosing_another_button_forgets_the_size_base() {
    let mut screen = Screen::with(DECK);
    choose(&mut screen, "aa");
    screen.click_named("Size, 2 x 2", Role::RadioButton);
    assert!(screen.view.size_base.is_some());
    choose(&mut screen, "bb");
    assert!(screen.view.size_base.is_none());
}

#[test]
fn a_size_choice_is_as_high_as_in_the_mock_up_about_58_points() {
    let mut screen = Screen::with(DECK);
    choose(&mut screen, "aa");
    let (_, _, bounds) = screen
        .boxes
        .iter()
        .find(|(label, _, _)| label == "Size, 2 x 1")
        .expect("the choice is drawn")
        .clone();
    assert!((bounds.height() - 58.0).abs() <= 1.0, "{bounds:?}");
}
