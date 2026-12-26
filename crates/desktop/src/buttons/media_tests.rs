//! The Music and AI limits tiles on the deck of Your Decks: their size, what they
//! show at rest, a press that only chooses them, and a drag that moves them like
//! any tile.

use eframe::egui::{Pos2, vec2};

use super::screen_tests::*;

/// A tile of the window: 128 points, with gaps of 12.
const TILE: f32 = 128.0;
const GAP: f32 = 12.0;
/// What the Music tile says at rest.
const REST: &str = "What is playing shows here";

const FILE: &str = r##"
[[macros]]
id = "music"
label = "Music"
group = "Everyday"
kind = "music"
color = "#52CDEB"
icon = ":music-notes"

[[macros]]
id = "limits"
label = "Claude limits"
group = "Everyday"
kind = "limits"
limits = "claude"
color = "#B090FF"
icon = ":gauge"

[[macros]]
id = "mute"
label = "Mute"
group = "Everyday"
kind = "sound"
color = "#4FD69A"
icon = ":speaker-high"
"##;

/// The size a tile is drawn at, as the window draws it: its box on the screen.
fn drawn(screen: &Screen, name: &str) -> (f32, f32) {
    let (_, _, at) = screen
        .boxes
        .iter()
        .find(|(label, _, _)| label == name)
        .unwrap_or_else(|| panic!("{name} is not drawn: {:?}", screen.names));
    (at.width(), at.height())
}

fn centre_of(screen: &Screen, name: &str) -> Pos2 {
    screen
        .boxes
        .iter()
        .find(|(label, _, _)| label == name)
        .map(|(_, _, at)| at.center())
        .unwrap_or_else(|| panic!("{name} is not drawn: {:?}", screen.names))
}

#[test]
fn a_music_tile_is_four_tiles_wide_and_two_high() {
    let screen = Screen::with_text(FILE);
    let (width, height) = drawn(&screen, "Music, nothing playing");
    assert_eq!(width, 4.0 * TILE + 3.0 * GAP);
    assert_eq!(height, 2.0 * TILE + GAP);
}

#[test]
fn an_ai_limits_tile_is_two_tiles_wide_and_one_high_and_names_its_provider() {
    let screen = Screen::with_text(FILE);
    let (width, height) = drawn(&screen, "AI limits, Claude");
    assert_eq!(width, 2.0 * TILE + GAP);
    assert_eq!(height, TILE);
}

/// The head names the provider, says "resets in", and the lines are Claude's two periods.
#[test]
fn an_ai_limits_tile_names_its_provider_and_lists_its_periods() {
    let screen = Screen::with_text(FILE);
    drawn(&screen, "AI limits, Claude");
    for word in ["Claude", "resets in", "5 hours", "Week"] {
        assert!(
            screen.words.iter().any(|(words, _)| words == word),
            "{word} is painted: {:?}",
            screen.shown()
        );
    }
    assert!(
        !screen.words.iter().any(|(words, _)| words == "Month"),
        "Claude has no month"
    );
}

#[test]
fn a_music_tile_at_rest_says_what_is_playing_shows_here() {
    let screen = Screen::with_text(FILE);
    assert!(
        screen.words.iter().any(|(words, _)| words == REST),
        "the rest words are painted: {:?}",
        screen.shown()
    );
}

#[test]
fn a_press_on_a_media_tile_chooses_it_and_writes_nothing() {
    let mut screen = Screen::with_text(FILE);
    let before = std::fs::read_to_string(&screen.path).expect("read");
    screen.click(centre_of(&screen, "Music, nothing playing"));
    assert_eq!(screen.chosen(), Some("music"));
    assert_eq!(std::fs::read_to_string(&screen.path).expect("read"), before);
    screen.click(centre_of(&screen, "AI limits, Claude"));
    assert_eq!(screen.chosen(), Some("limits"));
    assert_eq!(std::fs::read_to_string(&screen.path).expect("read"), before);
}

#[test]
fn a_media_tile_is_dragged_to_a_free_place_like_any_tile() {
    let mut screen = Screen::with_text(FILE);
    let from = centre_of(&screen, "Music, nothing playing");
    // Two rows down: the tile is four wide, so it lands on the left of row 3's place.
    let step = TILE + GAP;
    let to = from + vec2(0.0, 2.0 * step);
    screen.drag_to(from, to);
    screen.drop_at(to);
    assert_eq!(screen.place_of("music"), Some((2, 0)));
    assert_eq!(screen.ids().len(), 3, "nothing was lost");
}
