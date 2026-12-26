//! The Music and AI limits tiles on the way: "Music on your deck" on "Sound and mic"
//! (first, over the whole width), AI limits on "Control this PC" with "Which one?",
//! "Already on this deck" for a deck that has its Music tile, and what is stored.

use super::*;
use crate::buttons::way::reach::{Reach, answer_for_this_test};
use deck_host::levels::Offers;

const DECK: &[(&str, &str)] = &[("aa", "One"), ("bb", "One")];
const LAST_TITLE: &str = "This is your tile";
const WHICH_TITLE: &str = "Which one?";

/// This PC offers the given levels, and keys and a mic of one program.
fn offering(levels: Offers) {
    answer_for_this_test(Reach {
        keys: true,
        mic: true,
        levels,
    });
}

fn open_way_on(screen: &mut Screen, page: &str) {
    screen.press(Key::N);
    screen.settle();
    screen.click_on(page);
    screen.settle();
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

/// A deck "One" with a Music tile of its own, and the ordinary buttons.
fn with_music_on_one() -> Screen {
    let text = format!(
        "{}\n[[macros]]\nid = \"music\"\nlabel = \"Music player\"\ngroup = \"One\"\nkind = \"music\"\ncolor = \"#52CDEB\"\nicon = \":music-notes\"\n",
        DECK.iter()
            .map(|(id, group)| format!(
                "[[macros]]\nid = \"{id}\"\nlabel = \"{id}\"\ngroup = \"{group}\"\ncommand = \"prog\"\n\n"
            ))
            .collect::<String>()
    );
    Screen::with_text(&text)
}

/// The Music tile is the first tile of "Music and videos", over the whole width, and
/// the keys come after it on lines of three.
#[test]
fn music_on_your_deck_is_the_first_tile_of_music_and_videos_over_the_whole_width() {
    let mut screen = Screen::with(DECK);
    open_way_on(&mut screen, "Sound and mic");
    let music = screen
        .boxes
        .iter()
        .find(|(label, _, _)| label.starts_with("Music on your deck"))
        .map(|(_, _, at)| *at)
        .unwrap_or_else(|| panic!("the tile is not shown: {:?}", screen.names));
    let next = screen
        .boxes
        .iter()
        .find(|(label, _, _)| label.starts_with("Next song"))
        .map(|(_, _, at)| *at)
        .unwrap_or_else(|| panic!("Next song is not shown: {:?}", screen.names));
    assert!(
        music.width() > 2.0 * next.width(),
        "{music:?} is not the whole width"
    );
    assert!(music.bottom() <= next.top() + 1.0, "the keys come after it");
    assert!(shows(&screen, "What is playing, with its buttons"));
}

/// AI limits is a card of "Control this PC", and "Which one?" lists the three providers.
#[test]
fn ai_limits_is_a_card_of_control_this_pc_and_asks_which_one() {
    offering(Offers::default());
    let mut screen = Screen::with(DECK);
    open_way_on(&mut screen, "Control this PC");
    screen.click_on("AI limits");
    screen.settle();
    assert!(shows(&screen, WHICH_TITLE), "{:?}", screen.shown());
    for name in ["Claude", "OpenCode Go", "Antigravity"] {
        assert!(shows(&screen, name), "{name}: {:?}", screen.shown());
    }
}

/// Picking Claude makes an AI limits button of Claude, which is stored only when added.
#[test]
fn picking_claude_makes_the_limits_button_and_it_is_stored_when_added() {
    offering(Offers::default());
    let mut screen = Screen::with(DECK);
    let before = file(&screen);
    open_way_on(&mut screen, "Control this PC");
    screen.click_on("AI limits");
    screen.settle();
    screen.click_on("Claude");
    screen.settle();
    assert!(shows(&screen, LAST_TITLE), "{:?}", screen.shown());
    assert_eq!(file(&screen), before, "nothing is stored before Add");
    screen.click_on("Add to my deck");
    screen.settle();
    let text = file(&screen);
    assert!(text.contains("kind = \"limits\""), "{text}");
    assert!(text.contains("limits = \"claude\""), "{text}");
    assert!(text.contains("label = \"Claude limits\""), "{text}");
}

/// "Music on your deck" makes the Music tile when the deck has none yet.
#[test]
fn music_on_your_deck_is_made_and_stored_when_the_deck_has_none() {
    let mut screen = Screen::with(DECK);
    open_way_on(&mut screen, "Sound and mic");
    screen.click_on("Music on your deck");
    screen.settle();
    assert!(shows(&screen, LAST_TITLE), "{:?}", screen.shown());
    screen.click_on("Add to my deck");
    screen.settle();
    assert!(
        file(&screen).contains("kind = \"music\""),
        "{}",
        file(&screen)
    );
}

/// With a Music tile on the open deck the entry says so, and leads to that tile.
#[test]
fn music_already_on_this_deck_says_so_and_leads_to_it() {
    let mut screen = with_music_on_one();
    let before = file(&screen);
    open_way_on(&mut screen, "Sound and mic");
    assert!(
        shows(&screen, "Already on this deck"),
        "{:?}",
        screen.shown()
    );
    screen.click_on("Music on your deck");
    screen.settle();
    assert_eq!(screen.chosen(), Some("music"));
    assert_eq!(file(&screen), before, "no second Music tile is made");
    assert!(!shows(&screen, LAST_TITLE), "the way is closed");
}

/// A deck "One" with a Music tile and an AI limits tile of Claude, and two buttons.
fn tiles_on_one() -> Screen {
    let text = format!(
        "{}\n[[macros]]\nid = \"music\"\nlabel = \"Music player\"\ngroup = \"One\"\nkind = \"music\"\ncolor = \"#52CDEB\"\nicon = \":music-notes\"\n\n[[macros]]\nid = \"limits\"\nlabel = \"Claude limits\"\ngroup = \"One\"\nkind = \"limits\"\nlimits = \"claude\"\ncolor = \"#B090FF\"\nicon = \":gauge\"\n",
        DECK.iter()
            .map(|(id, group)| format!(
                "[[macros]]\nid = \"{id}\"\nlabel = \"{id}\"\ngroup = \"{group}\"\ncommand = \"prog\"\n\n"
            ))
            .collect::<String>()
    );
    Screen::with_text(&text)
}

fn centre_of(screen: &Screen, name: &str) -> eframe::egui::Pos2 {
    screen
        .boxes
        .iter()
        .find(|(label, _, _)| label.starts_with(name))
        .map(|(_, _, at)| at.center())
        .unwrap_or_else(|| panic!("{name} is not drawn: {:?}", screen.names))
}

/// A tile that only shows has no Try it, no Change, no picture and no colour; its
/// column has its sentence, and Delete.
#[test]
fn a_music_tile_column_has_its_sentence_and_no_picture_or_try_it() {
    let mut screen = tiles_on_one();
    screen.click(centre_of(&screen, "Music, nothing playing"));
    screen.settle();
    assert_eq!(screen.chosen(), Some("music"));
    assert!(
        said(&screen, "It shows what is playing, with its buttons."),
        "{:?}",
        screen.names
    );
    for gone in ["Try it", "Change", "Picture", "Colour", "Name", "Size"] {
        assert!(
            !shows(&screen, gone),
            "{gone} is shown: {:?}",
            screen.shown()
        );
    }
    assert!(shows(&screen, "Delete"), "{:?}", screen.shown());
}

/// AI limits has its name and its program, which is saved when it is chosen.
#[test]
fn an_ai_limits_column_has_its_name_and_its_program_which_is_saved() {
    let mut screen = tiles_on_one();
    screen.click(centre_of(&screen, "AI limits, Claude"));
    screen.settle();
    assert_eq!(screen.chosen(), Some("limits"));
    assert!(
        said(&screen, "It shows how much of your Claude limit is used."),
        "{:?}",
        screen.names
    );
    assert!(shows(&screen, "Name"), "{:?}", screen.shown());
    assert!(shows(&screen, "Program"), "{:?}", screen.shown());
    assert!(!shows(&screen, "Try it"), "{:?}", screen.shown());
    screen.click_on("Antigravity");
    screen.settle();
    let text = file(&screen);
    assert!(text.contains("limits = \"antigravity\""), "{text}");
}

/// The last page of a Music tile is "This is your tile": it is ready, asks nothing, and
/// has no picture, colour, question or try. Its preview is the tile itself.
#[test]
fn the_last_page_of_a_music_tile_is_ready_and_asks_nothing() {
    let mut screen = Screen::with(DECK);
    open_way_on(&mut screen, "Sound and mic");
    screen.click_on("Music on your deck");
    screen.settle();
    assert!(shows(&screen, "This is your tile"), "{:?}", screen.shown());
    assert!(
        shows(&screen, "It is ready. Just add it."),
        "{:?}",
        screen.shown()
    );
    // "Name" is not checked: the column of the deck has a Name of its own.
    for gone in ["Picture", "Color", "Try it", "Ask me first", "If you want"] {
        assert!(
            !shows(&screen, gone),
            "{gone} is shown: {:?}",
            screen.shown()
        );
    }
    assert!(
        shows(&screen, "What is playing shows here"),
        "the preview is the tile: {:?}",
        screen.shown()
    );
}

/// The last page of an AI limits tile has its name and no picture, colour, question or try.
#[test]
fn the_last_page_of_an_ai_limits_tile_has_its_name_only() {
    offering(Offers::default());
    let mut screen = Screen::with(DECK);
    open_way_on(&mut screen, "Control this PC");
    screen.click_on("AI limits");
    screen.settle();
    screen.click_on("Claude");
    screen.settle();
    assert!(shows(&screen, "This is your tile"), "{:?}", screen.shown());
    assert!(shows(&screen, "Name"), "{:?}", screen.shown());
    for gone in ["Picture", "Color", "Try it", "Ask me first"] {
        assert!(
            !shows(&screen, gone),
            "{gone} is shown: {:?}",
            screen.shown()
        );
    }
}

/// Going back from "Put it to sleep" and making a tile of it: the file has no question
/// and no picture for the tile.
#[test]
fn a_tile_made_after_a_sleep_button_is_saved_without_its_question_or_picture() {
    let mut screen = Screen::with(DECK);
    open_way_on(&mut screen, "Sound and mic");
    screen.click_on("Music on your deck");
    screen.settle();
    screen.click_on("Add to my deck");
    screen.settle();
    let text = file(&screen);
    let tile = text
        .split("kind = \"music\"")
        .nth(1)
        .expect("the tile is written");
    let tile = tile.split("[[macros]]").next().unwrap_or(tile);
    assert!(!tile.contains("confirm"), "{tile}");
    assert!(!tile.contains("icon"), "{tile}");
    assert!(!tile.contains("color"), "{tile}");
}
