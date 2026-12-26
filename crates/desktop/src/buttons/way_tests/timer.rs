//! The timer tile on the way: "Timer" on "Control this PC" after the AI limits, found by
//! typing its words, and its last page "This is your tile" with its name only.

use super::*;
use crate::buttons::way::reach::{Reach, answer_for_this_test};
use deck_host::levels::Offers;

const DECK: &[(&str, &str)] = &[("aa", "One"), ("bb", "One")];

fn offering(levels: Offers) {
    answer_for_this_test(Reach {
        keys: true,
        mic: true,
        levels,
    });
}

fn shows(screen: &Screen, text: &str) -> bool {
    screen.find(text).is_some()
}

/// Whether the sentence of a button is painted as `words` (its pieces, without spaces, read the same).
fn said(screen: &Screen, words: &str) -> bool {
    let joined: String = screen.shown().concat();
    let spaceless = |text: &str| text.split_whitespace().collect::<String>();
    spaceless(&joined).contains(&spaceless(words))
}

fn file(screen: &Screen) -> String {
    std::fs::read_to_string(&screen.path).expect("read")
}

/// "Timer" is a card of "Control this PC", after the AI limits, and its last page is "This is your tile"
/// with the name and none of the picture, colour, question or try.
#[test]
fn timer_is_a_card_after_ai_limits_and_its_last_page_asks_for_a_name_only() {
    offering(Offers::default());
    let mut screen = Screen::with(DECK);
    screen.press(Key::N);
    screen.settle();
    screen.click_on("Control this PC");
    screen.settle();
    assert!(
        shows(&screen, "Runs and rings on this PC"),
        "{:?}",
        screen.shown()
    );
    screen.click_on("Timer");
    screen.settle();
    assert!(shows(&screen, "This is your tile"), "{:?}", screen.shown());
    assert!(shows(&screen, "Name"), "{:?}", screen.shown());
    for gone in ["Picture", "Color", "Try it", "Ask me first", "If you want"] {
        assert!(
            !shows(&screen, gone),
            "{gone} is shown: {:?}",
            screen.shown()
        );
    }
}

/// Typing "tea" finds the timer, and "Add to my deck" stores a timer tile (`kind = "timer"`).
#[test]
fn typing_tea_finds_the_timer_and_adding_it_stores_a_timer_tile() {
    offering(Offers::default());
    let mut screen = Screen::with(DECK);
    screen.press(Key::N);
    screen.settle();
    screen.type_text("tea");
    assert!(shows(&screen, "Timer"), "{:?}", screen.shown());
    screen.click_on("Timer");
    screen.settle();
    screen.click_on("Add to my deck");
    screen.settle();
    let text = file(&screen);
    assert!(text.contains("kind = \"timer\""), "{text}");
}

/// A stored timer tile: its column says what it does, asks its name only, and has "Move to ..." and Delete
/// at the foot. Its name is the only field: no picture, colour, question or try.
#[test]
fn a_stored_timer_tile_has_its_sentence_and_its_name_in_its_column() {
    let text = format!(
        "{}[[macros]]\nid = \"tea\"\nlabel = \"Tea\"\ngroup = \"One\"\nkind = \"timer\"\ncolor = \"#AC93FF\"\n",
        DECK.iter()
            .map(|(id, group)| format!(
                "[[macros]]\nid = \"{id}\"\nlabel = \"{id}\"\ngroup = \"{group}\"\ncommand = \"prog\"\n\n"
            ))
            .collect::<String>()
    );
    let mut screen = Screen::with_text(&text);
    // the tile at rest says "Set timer", as the phone's does
    screen.click_on("Set timer");
    screen.settle();
    assert!(
        said(&screen, "It sets a timer that rings on this PC."),
        "{:?}",
        screen.shown()
    );
    assert!(shows(&screen, "Name"), "{:?}", screen.shown());
    for gone in ["Picture", "Color", "Try it", "Ask me first"] {
        assert!(
            !shows(&screen, gone),
            "{gone} is shown: {:?}",
            screen.shown()
        );
    }
}
