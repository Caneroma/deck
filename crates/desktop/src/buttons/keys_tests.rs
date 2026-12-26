//! What the keys of "Your Decks" do, over the row of decks and the grid.

use deck_host::macros::tiles::{Size, Tile};

use super::*;

/// Three decks, the first open, with five buttons in four columns:
/// cells 0 1 2 3 / 4, Add at (1, 1) and an empty row under them.
fn board() -> Board {
    Board {
        decks: 3,
        open: 0,
        buttons: 5,
        ..Board::default()
    }
}

fn cells() -> Cells {
    let five = [0, 1, 2, 3, 4].map(|i| Tile {
        size: Size::new(1, 1),
        stored: Some(if i < 4 {
            Place::new(0, i)
        } else {
            Place::new(1, 0)
        }),
    });
    Cells::of(&five)
}

/// A button, a two-wide wheel below it two rows down, and gaps: Add is at (0, 1).
fn gaps() -> (Board, Cells) {
    let things = [
        Tile {
            size: Size::new(1, 1),
            stored: Some(Place::new(0, 0)),
        },
        Tile {
            size: Size::new(2, 1),
            stored: Some(Place::new(2, 1)),
        },
    ];
    let board = Board {
        decks: 1,
        buttons: 2,
        undo: true,
        ..Board::default()
    };
    (board, Cells::of(&things))
}

fn plain(spot: Spot, key: Key, board: Board) -> Act {
    decide(spot, key, Modifiers::NONE, &board, &cells())
}

#[test]
fn arrows_go_to_the_neighbour_in_their_direction() {
    let b = board();
    assert_eq!(plain(Spot::Cell(0), Key::ArrowRight, b), Act::Cell(1));
    assert_eq!(plain(Spot::Cell(0), Key::ArrowDown, b), Act::Cell(4));
    assert_eq!(plain(Spot::Cell(4), Key::ArrowUp, b), Act::Cell(0));
    assert_eq!(
        plain(Spot::Cell(4), Key::ArrowRight, b),
        Act::Cell(5),
        "Add"
    );
    assert_eq!(plain(Spot::Cell(3), Key::ArrowRight, b), Act::Nothing);
    assert_eq!(plain(Spot::Cell(4), Key::ArrowLeft, b), Act::Menu);
    assert_eq!(plain(Spot::Cell(1), Key::ArrowUp, b), Act::Deck(0));
    assert_eq!(plain(Spot::Tab, Key::ArrowDown, b), Act::Cell(0));
    assert_eq!(
        plain(Spot::Cell(3), Key::ArrowDown, b),
        Act::Free(Place::new(1, 3)),
        "the free place under it"
    );
    assert_eq!(
        plain(Spot::Free(Place::new(2, 0)), Key::ArrowDown, b),
        Act::Nothing
    );
}

#[test]
fn free_places_are_gone_through_and_a_wide_button_is_one_neighbour() {
    let (board, cells) = gaps();
    let act = |spot, key| decide(spot, key, Modifiers::NONE, &board, &cells);
    assert_eq!(act(Spot::Cell(0), Key::ArrowRight), Act::Cell(2), "Add");
    assert_eq!(
        act(Spot::Cell(0), Key::ArrowDown),
        Act::Free(Place::new(1, 0))
    );
    assert_eq!(
        act(Spot::Free(Place::new(1, 2)), Key::ArrowDown),
        Act::Cell(1),
        "into the wheel from either of its places"
    );
    assert_eq!(
        act(Spot::Cell(1), Key::ArrowLeft),
        Act::Free(Place::new(2, 0))
    );
    assert_eq!(
        act(Spot::Cell(1), Key::ArrowRight),
        Act::Free(Place::new(2, 3)),
        "a wheel is two wide, the next place is the third from its left"
    );
    assert_eq!(
        act(Spot::Cell(1), Key::ArrowDown),
        Act::Free(Place::new(3, 1))
    );
    assert_eq!(act(Spot::Free(Place::new(3, 1)), Key::ArrowDown), Act::Undo);
    assert_eq!(act(Spot::Undo, Key::ArrowUp), Act::Cell(1));
    assert_eq!(act(Spot::Tab, Key::Home), Act::Cell(0));
    assert_eq!(act(Spot::Tab, Key::End), Act::Cell(1));
    assert_eq!(act(Spot::Free(Place::new(1, 0)), Key::Enter), Act::Nothing);
    assert_eq!(act(Spot::Free(Place::new(1, 0)), Key::Delete), Act::Nothing);
    assert_eq!(act(Spot::Free(Place::new(1, 0)), Key::N), Act::NewButton);
}

#[test]
fn an_arrow_from_or_to_a_button_two_tiles_high_goes_past_all_of_it() {
    let tall = [
        Tile {
            size: Size::new(2, 2),
            stored: Some(Place::new(0, 0)),
        },
        Tile {
            size: Size::new(1, 1),
            stored: Some(Place::new(2, 0)),
        },
    ];
    let cells = Cells::of(&tall);
    let board = Board {
        decks: 1,
        buttons: 2,
        ..Board::default()
    };
    let act = |spot, key| decide(spot, key, Modifiers::NONE, &board, &cells);
    assert_eq!(
        act(Spot::Cell(0), Key::ArrowDown),
        Act::Cell(1),
        "not itself"
    );
    assert_eq!(act(Spot::Cell(1), Key::ArrowUp), Act::Cell(0));
    assert_eq!(
        act(Spot::Cell(0), Key::ArrowRight),
        Act::Cell(2),
        "Add, the next place"
    );
    assert_eq!(
        act(Spot::Cell(1), Key::ArrowDown),
        Act::Free(Place::new(3, 0))
    );
}

#[test]
fn shift_or_alt_with_arrows_takes_the_button_one_place() {
    let b = board();
    for held in [Modifiers::SHIFT, Modifiers::ALT] {
        let act = |spot, key| decide(spot, key, held, &b, &cells());
        assert_eq!(act(Spot::Cell(1), Key::ArrowRight), Act::Step(1, 0, 1));
        assert_eq!(act(Spot::Cell(1), Key::ArrowDown), Act::Step(1, 1, 0));
        assert_eq!(act(Spot::Cell(5), Key::ArrowLeft), Act::Nothing, "Add");
        assert_eq!(
            act(Spot::Free(Place::new(2, 0)), Key::ArrowLeft),
            Act::Nothing
        );
    }
}

#[test]
fn shift_or_alt_with_left_and_right_on_a_tab_moves_the_deck() {
    let b = Board { open: 1, ..board() };
    for held in [Modifiers::SHIFT, Modifiers::ALT] {
        let act = |key| decide(Spot::Tab, key, held, &b, &cells());
        assert_eq!(act(Key::ArrowLeft), Act::MoveDeck(1, 0));
        assert_eq!(act(Key::ArrowRight), Act::MoveDeck(1, 2));
        assert_eq!(act(Key::ArrowDown), Act::Nothing);
    }
    assert_eq!(
        decide(
            Spot::Tab,
            Key::ArrowLeft,
            Modifiers::SHIFT,
            &board(),
            &cells()
        ),
        Act::Nothing
    );
}

#[test]
fn the_tabs_are_a_row_that_ends_at_all_decks_and_new_deck() {
    let b = board();
    assert_eq!(plain(Spot::Tab, Key::ArrowRight, b), Act::Deck(1));
    assert_eq!(plain(Spot::Tab, Key::ArrowLeft, b), Act::Menu, "first tab");
    let last = Board { open: 2, ..b };
    assert_eq!(plain(Spot::Tab, Key::ArrowLeft, last), Act::Deck(1));
    assert_eq!(plain(Spot::Tab, Key::ArrowRight, last), Act::NewDeck);
    assert_eq!(plain(Spot::NewDeck, Key::ArrowLeft, last), Act::Deck(2));
    assert_eq!(plain(Spot::NewDeck, Key::ArrowRight, last), Act::Nothing);
    let crowded = Board {
        all_decks: true,
        ..last
    };
    assert_eq!(plain(Spot::Tab, Key::ArrowRight, crowded), Act::AllDecks);
    assert_eq!(
        plain(Spot::AllDecks, Key::ArrowRight, crowded),
        Act::NewDeck
    );
    assert_eq!(plain(Spot::NewDeck, Key::ArrowLeft, crowded), Act::AllDecks);
    assert_eq!(plain(Spot::AllDecks, Key::ArrowLeft, crowded), Act::Deck(2));
}

#[test]
fn enter_on_a_button_or_a_tab_goes_into_the_column_and_escape_back() {
    let b = board();
    assert_eq!(plain(Spot::Tab, Key::Enter, b), Act::IntoColumn);
    assert_eq!(plain(Spot::Cell(2), Key::Enter, b), Act::IntoColumn);
    // The Add place, New deck and Undo press themselves.
    for spot in [Spot::Cell(5), Spot::NewDeck, Spot::AllDecks, Spot::Undo] {
        assert_eq!(plain(spot, Key::Enter, b), Act::Nothing, "{spot:?}");
    }
    assert_eq!(plain(Spot::Column, Key::Escape, b), Act::Back);
    assert_eq!(plain(Spot::Cell(1), Key::Escape, b), Act::Nothing);
}

#[test]
fn page_keys_n_and_delete() {
    let b = Board { open: 1, ..board() };
    for spot in [Spot::Tab, Spot::Cell(3), Spot::Column, Spot::NewDeck] {
        assert_eq!(plain(spot, Key::PageUp, b), Act::Deck(0), "{spot:?}");
        assert_eq!(plain(spot, Key::PageDown, b), Act::Deck(2), "{spot:?}");
        assert_eq!(plain(spot, Key::N, b), Act::NewButton, "{spot:?}");
    }
    assert_eq!(plain(Spot::Tab, Key::PageUp, board()), Act::Nothing);
    assert_eq!(plain(Spot::Column, Key::Home, b), Act::Nothing);
    assert_eq!(plain(Spot::Tab, Key::Delete, b), Act::DeleteDeck);
    assert_eq!(plain(Spot::Cell(3), Key::Delete, b), Act::DeleteButton(3));
    assert_eq!(plain(Spot::Column, Key::Delete, b), Act::DeleteChosen);
    assert_eq!(plain(Spot::Cell(5), Key::Delete, b), Act::Nothing, "Add");
}

#[test]
fn nothing_acts_while_a_field_is_typed_in_keys_are_recorded_or_something_is_open() {
    let keys = [
        Key::ArrowLeft,
        Key::ArrowRight,
        Key::ArrowUp,
        Key::ArrowDown,
        Key::Enter,
        Key::PageUp,
        Key::PageDown,
        Key::Home,
        Key::End,
        Key::N,
        Key::Delete,
    ];
    let b = board();
    let busy = [
        Board { typing: true, ..b },
        Board {
            recording: true,
            ..b
        },
        Board { held: true, ..b },
    ];
    for board in busy {
        for key in keys {
            for spot in [Spot::Tab, Spot::Cell(1), Spot::Column] {
                assert_eq!(plain(spot, key, board), Act::Nothing, "{key:?} {board:?}");
            }
        }
    }
    // Esc still leaves a field of the column.
    let typing = Board { typing: true, ..b };
    assert_eq!(plain(Spot::Column, Key::Escape, typing), Act::Back);
    for key in [Key::ArrowDown, Key::N, Key::Delete, Key::PageDown] {
        assert_eq!(plain(Spot::Elsewhere, key, b), Act::Nothing);
        assert_eq!(
            decide(Spot::Cell(1), key, Modifiers::COMMAND, &b, &cells()),
            Act::Nothing
        );
    }
}

#[test]
fn an_empty_deck_has_add_and_no_deck_at_all_still_has_new_deck() {
    let empty = Board {
        decks: 1,
        ..Board::default()
    };
    let cells = Cells::of(&[]);
    let act = |spot, key| decide(spot, key, Modifiers::NONE, &empty, &cells);
    assert_eq!(act(Spot::Tab, Key::ArrowDown), Act::Cell(0), "Add");
    assert_eq!(act(Spot::Tab, Key::Home), Act::Nothing);
    assert_eq!(act(Spot::Tab, Key::ArrowRight), Act::NewDeck);
}
