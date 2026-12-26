//! The deck as a grid of square tiles, frame by frame: dragging a button to any
//! free place, making one on a free place, a button of two tiles, the old places
//! of a deck read as they are, the line under the fourth row, and what is written.

use deck_host::macros::places::Place;
use eframe::egui::{Key, Pos2, vec2};

use super::model::CELL_GAP;
use super::places;
use super::screen_tests::*;

const DECK: &[(&str, &str)] = &[("aa", "One"), ("bb", "One"), ("xx", "Two")];

fn file(screen: &Screen) -> String {
    std::fs::read_to_string(&screen.path).expect("read")
}

/// How far one place is from the next, sideways and down: a tile and its gap.
fn step(screen: &Screen) -> f32 {
    let left_of = |name: &str| {
        screen
            .boxes
            .iter()
            .find(|(label, _, _)| label == name)
            .map(|(_, _, at)| at.left())
            .unwrap_or_else(|| panic!("{name} is not drawn: {:?}", screen.names))
    };
    // Row 2, places 3 and 4: free in every deck of these tests, and drawn at the default height.
    left_of("Free place, row 2, place 4") - left_of("Free place, row 2, place 3")
}

fn drag(screen: &mut Screen, from: Pos2, to: Pos2) {
    screen.drag_to(from, to);
    screen.drop_at(to);
}

#[test]
fn a_tile_is_128_points_in_the_window_with_gaps_of_12() {
    let screen = Screen::with(DECK);
    assert_eq!(step(&screen), 128.0 + CELL_GAP);
    assert_eq!(places::side(548.0), 128.0, "the room of the window");
}

#[test]
fn a_button_is_dragged_to_any_free_place_and_the_gaps_stay() {
    let mut screen = Screen::with(DECK);
    assert!(
        !file(&screen).contains("[macros.place]"),
        "nothing was moved"
    );
    let (from, one) = (screen.at("aa"), step(&screen));
    // Two places right and one row down, which is the empty row.
    drag(&mut screen, from, from + vec2(2.0 * one, one));
    assert_eq!(screen.place_of("aa"), Some((1, 2)));
    assert_eq!(
        screen.place_of("bb"),
        Some((0, 1)),
        "written where it stood"
    );
    assert_eq!(screen.place_of("xx"), None, "another deck is left alone");
    assert_eq!(screen.ids(), ["aa", "bb", "xx"]);
    // The first place is free now: Add stands there.
    let add = screen.view.keyboard.cells.add;
    assert_eq!((add.row, add.column), (0, 0));
}

#[test]
fn a_drag_that_ends_where_it_started_writes_nothing() {
    let mut screen = Screen::with(DECK);
    let before = file(&screen);
    let from = screen.at("aa");
    screen.drag_to(from, from + vec2(20.0, 10.0));
    screen.drop_at(from);
    assert_eq!(file(&screen), before);
}

#[test]
fn a_press_on_a_free_place_makes_the_button_there() {
    let mut screen = Screen::with(DECK);
    let (first, one) = (screen.at("aa"), step(&screen));
    screen.click(first + vec2(one, one));
    assert!(screen.view.way.is_some(), "the way opens");
    screen.type_text("youtube.com");
    screen.press(Key::Enter);
    screen.click_on("Add to my deck");
    assert_eq!(screen.place_of("youtube"), Some((1, 1)));
    assert_eq!(screen.place_of("aa"), Some((0, 0)));
}

#[test]
fn a_deck_arranged_for_the_tablet_shows_its_places_with_four_in_a_row() {
    let text = r#"
[[macros]]
id = "aa"
label = "aa"
group = "One"
command = "prog"
[macros.place]
tablet = [1, 3]

[[macros]]
id = "bb"
label = "bb"
group = "One"
command = "prog"
[macros.place]
tablet = [0, 0]
"#;
    let screen = Screen::with_text(text);
    let shown: Vec<Place> = screen.view.keyboard.cells.places.clone();
    assert_eq!(shown, [Place::new(1, 3), Place::new(0, 0)]);
    assert_eq!(screen.view.keyboard.cells.columns, 4);
    assert_eq!(
        screen.place_of("aa"),
        None,
        "the file keeps the tablet's places until something is moved"
    );
}

#[test]
fn a_two_by_two_button_keeps_its_size_when_dragged_and_is_written_with_it() {
    let text = r#"
[[macros]]
id = "aa"
label = "aa"
group = "One"
command = "prog"
[macros.place]
at = [0, 0]
size = [2, 2]

[[macros]]
id = "bb"
label = "bb"
group = "One"
command = "prog"
"#;
    let mut screen = Screen::with_text(text);
    let (from, one) = (screen.at("aa"), step(&screen));
    drag(&mut screen, from, from + vec2(0.0, one));
    assert_eq!(screen.place_of("aa"), Some((1, 0)));
    assert_eq!(screen.size_of("aa"), Some((2, 2)), "the size is kept");
    assert_eq!(
        screen.place_of("bb"),
        Some((0, 2)),
        "what stood free fills the rest"
    );
}

#[test]
fn the_line_under_the_fourth_row_shows_only_when_something_stands_in_the_fifth() {
    let lower = r#"
[[macros]]
id = "aa"
label = "aa"
group = "One"
command = "prog"
[macros.place]
at = [4, 0]
"#;
    let line = "Your phone shows this much at once";
    // Taller, so that the fifth row is in view without a scroll.
    let tall = |mut screen: Screen| {
        screen.size = vec2(1200.0, 1000.0);
        screen.settle();
        screen
    };
    assert!(tall(Screen::with_text(lower)).find(line).is_some());
    let higher = lower.replace("at = [4, 0]", "at = [3, 0]");
    assert!(tall(Screen::with_text(&higher)).find(line).is_none());
    assert!(tall(Screen::with(DECK)).find(line).is_none());
}

#[test]
fn a_button_taken_to_another_deck_gets_the_first_free_place_there() {
    let mut screen = Screen::with(DECK);
    let (from, one) = (screen.at("aa"), step(&screen));
    drag(&mut screen, from, from + vec2(2.0 * one, one));
    let (held, tab) = (screen.at("aa"), screen.at("Two"));
    drag(&mut screen, held, tab);
    let moved = ("aa".to_string(), "Two".to_string());
    assert!(
        screen.decks_of().contains(&moved),
        "{:?}",
        screen.decks_of()
    );
    assert_eq!(screen.place_of("aa"), None);
}

/// A deck "One" with a Music tile (4 by 2) and two buttons, and a deck "Two" with one.
fn with_music(place: &str) -> Screen {
    let text = format!(
        r##"
[[macros]]
id = "music"
label = "Music player"
group = "One"
kind = "music"
color = "#52CDEB"
icon = ":music-notes"
{place}

[[macros]]
id = "aa"
label = "aa"
group = "One"
command = "prog"

[[macros]]
id = "bb"
label = "bb"
group = "One"
command = "prog"

[[macros]]
id = "xx"
label = "xx"
group = "Two"
command = "prog"
"##
    );
    Screen::with_text(&text)
}

/// The tile of the Music tile, as the window draws it: its box.
fn music_box(screen: &Screen) -> (f32, f32) {
    let (_, _, at) = screen
        .boxes
        .iter()
        .find(|(label, _, _)| label == "Music, nothing playing")
        .unwrap_or_else(|| panic!("not drawn: {:?}", screen.names));
    (at.width(), at.height())
}

/// A Music tile dragged to a free place keeps its four by two, and the buttons in its
/// way go to the next free places.
#[test]
fn a_four_by_two_tile_is_dragged_to_a_free_place_and_keeps_its_size() {
    let mut screen = with_music("");
    let (from, one) = (screen.at("What is playing shows here"), 128.0 + CELL_GAP);
    drag(&mut screen, from, from + vec2(0.0, one));
    let (row, column) = screen.place_of("music").expect("written");
    assert_eq!((row, column), (1, 0));
    assert_eq!(
        music_box(&screen),
        (4.0 * 128.0 + 3.0 * 12.0, 2.0 * 128.0 + 12.0)
    );
    for id in ["aa", "bb"] {
        let at = screen.place_of(id).expect("written");
        let inside = (1..3).contains(&at.0) && at.1 < 4;
        assert!(!inside, "{id} is in the tile at {at:?}");
    }
    assert_eq!(screen.ids(), ["music", "aa", "bb", "xx"]);
}

/// A Music tile dropped where it would leave the row lands on the left of it.
#[test]
fn a_four_by_two_tile_dropped_at_the_right_lands_on_the_left_of_the_row() {
    let mut screen = with_music("");
    let (from, one) = (screen.at("What is playing shows here"), 128.0 + CELL_GAP);
    drag(&mut screen, from, from + vec2(2.0 * one, one));
    assert_eq!(screen.place_of("music").map(|(_, column)| column), Some(0));
}

/// Shift and an arrow move a Music tile one place, and it stops at the edge of the row.
#[test]
fn shift_and_arrows_move_a_four_by_two_tile_and_it_stops_at_the_edge() {
    let mut screen = with_music("");
    screen.click_on("What is playing shows here");
    screen.settle();
    screen.shift(Key::ArrowDown);
    assert_eq!(screen.place_of("music"), Some((1, 0)));
    screen.shift(Key::ArrowRight);
    assert_eq!(
        screen.place_of("music"),
        Some((1, 0)),
        "a wide tile does not leave the row"
    );
    screen.shift(Key::ArrowUp);
    assert_eq!(screen.place_of("music"), Some((0, 0)));
}

/// A Music tile is moved to another deck like any button and takes its first free place there.
#[test]
fn a_four_by_two_tile_taken_to_another_deck_takes_the_first_free_place_there() {
    let mut screen = with_music("");
    let (held, tab) = (screen.at("What is playing shows here"), screen.at("Two"));
    drag(&mut screen, held, tab);
    assert!(
        screen
            .decks_of()
            .contains(&("music".to_string(), "Two".to_string())),
        "{:?}",
        screen.decks_of()
    );
    assert_eq!(screen.place_of("music"), None);
}

/// "Move to ..." in the column moves a Music tile to another deck.
#[test]
fn move_to_takes_a_four_by_two_tile_to_another_deck() {
    let mut screen = with_music("");
    screen.click_on("What is playing shows here");
    screen.settle();
    screen.click_on("Move to ...");
    screen.settle();
    screen.click_last_on("Two");
    screen.settle();
    assert!(
        screen
            .decks_of()
            .contains(&("music".to_string(), "Two".to_string())),
        "{:?}",
        screen.decks_of()
    );
}

/// Delete takes a Music tile away, and Undo brings it back to its deck.
#[test]
fn undo_brings_a_deleted_music_tile_back_to_its_deck() {
    let mut screen = with_music("");
    screen.click_on("What is playing shows here");
    screen.settle();
    screen.click_on("Delete");
    screen.settle();
    assert!(!screen.ids().contains(&"music".to_string()));
    screen.click_on("Undo");
    screen.settle();
    assert!(
        screen
            .decks_of()
            .contains(&("music".to_string(), "One".to_string())),
        "{:?}",
        screen.decks_of()
    );
}

/// The dashed place for a new button is never inside a Music tile.
#[test]
fn the_add_place_is_never_under_a_four_by_two_tile() {
    let screen = with_music("[macros.place]\nat = [0, 0]");
    let add = screen.view.keyboard.cells.add;
    assert!(add.row >= 2, "the add place is at {add:?}, under the tile");
}
