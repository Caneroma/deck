//! What a key does in "Your Decks", with no drawing: where the keyboard is, what
//! stands on the screen, and the key give one act. The window does the act
//! (`keyboard.rs`).

use deck_host::macros::places::Place;
use deck_host::macros::tiles::Size;
use eframe::egui::{Key, Modifiers};

use super::places::Cells;

/// Where the keyboard is. With nothing focused it is on what is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// The tab of the open deck.
    Tab,
    /// The button for all decks, in a row that scrolls.
    AllDecks,
    NewDeck,
    /// A button of the grid, and after the buttons the Add place.
    Cell(usize),
    /// A free place of the grid.
    Free(Place),
    /// Undo in the bar under the deck.
    Undo,
    /// Something in the column on the right.
    Column,
    /// The side menu or anything else that is not of this section.
    Elsewhere,
}

/// What stands on the screen.
#[derive(Clone, Copy, Debug, Default)]
pub struct Board {
    pub decks: usize,
    pub open: usize,
    /// The buttons of the open deck, the Add place not counted.
    pub buttons: usize,
    /// The button for all decks stands beside the row.
    pub all_decks: bool,
    pub undo: bool,
    /// A text field has the keyboard.
    pub typing: bool,
    /// Keys are being recorded.
    pub recording: bool,
    /// A list, a question, the large editor or a drag has the keys.
    pub held: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Nothing,
    /// Open this deck, choose it and put the keyboard on its tab.
    Deck(usize),
    /// Put the keyboard on this button (or Add); a button there is chosen.
    Cell(usize),
    /// Put the keyboard on this free place.
    Free(Place),
    AllDecks,
    NewDeck,
    Undo,
    /// Back to the side menu.
    Menu,
    /// Take the button one place: rows down, places to the right.
    Step(usize, i32, i32),
    MoveDeck(usize, usize),
    /// Into the first field of the column.
    IntoColumn,
    /// Back from the column to what is chosen.
    Back,
    NewButton,
    DeleteButton(usize),
    DeleteDeck,
    DeleteChosen,
}

/// The act of `key` with the keyboard at `spot`, over the grid `cells`.
pub fn decide(spot: Spot, key: Key, modifiers: Modifiers, board: &Board, cells: &Cells) -> Act {
    let typed_away = modifiers.command || modifiers.ctrl;
    if board.recording || board.held || typed_away || spot == Spot::Elsewhere {
        return Act::Nothing;
    }
    let plain = !modifiers.shift && !modifiers.alt;
    // Esc also leaves a text field; no other key is taken from one.
    if key == Key::Escape {
        return if plain && spot == Spot::Column {
            Act::Back
        } else {
            Act::Nothing
        };
    }
    if board.typing {
        return Act::Nothing;
    }
    let way = match key {
        Key::ArrowLeft => Some((0, -1)),
        Key::ArrowRight => Some((0, 1)),
        Key::ArrowUp => Some((-1, 0)),
        Key::ArrowDown => Some((1, 0)),
        _ => None,
    };
    if !plain {
        return way.map_or(Act::Nothing, |way| moved(spot, way, board));
    }
    if let Some(way) = way {
        return arrow(spot, way, board, cells);
    }
    match key {
        Key::Enter => match spot {
            Spot::Tab if board.decks > 0 => Act::IntoColumn,
            Spot::Cell(i) if i < board.buttons => Act::IntoColumn,
            _ => Act::Nothing,
        },
        Key::PageUp if board.open > 0 => Act::Deck(board.open - 1),
        Key::PageDown if board.open + 1 < board.decks => Act::Deck(board.open + 1),
        // In the column these two belong to what has the keyboard there.
        Key::Home if spot != Spot::Column => cells.first_read().map_or(Act::Nothing, Act::Cell),
        Key::End if spot != Spot::Column => cells.last_read().map_or(Act::Nothing, Act::Cell),
        Key::N => Act::NewButton,
        Key::Delete => match spot {
            Spot::Tab if board.decks > 0 => Act::DeleteDeck,
            Spot::Cell(i) if i < board.buttons => Act::DeleteButton(i),
            Spot::Column => Act::DeleteChosen,
            _ => Act::Nothing,
        },
        _ => Act::Nothing,
    }
}

/// What stands at `place`: a button, the Add place or nothing.
fn go(place: Place, board: &Board, cells: &Cells) -> Act {
    match cells.thing_at(place) {
        Some(index) => Act::Cell(index),
        None if place == cells.add => Act::Cell(board.buttons),
        None => Act::Free(place),
    }
}

/// An arrow goes to the neighbour in its direction, free places too. From and to
/// a button that is two tiles high, down goes past all of it.
fn arrow(spot: Spot, way: (i32, i32), board: &Board, cells: &Cells) -> Act {
    let (rows, across) = way;
    let one = Size::new(1, 1);
    let (at, size) = match spot {
        Spot::Cell(i) if i < cells.places.len() => (cells.places[i], cells.sizes[i]),
        Spot::Cell(_) => (cells.add, one),
        Spot::Free(place) => (place, one),
        Spot::Tab => {
            return match across {
                -1 if board.open > 0 => Act::Deck(board.open - 1),
                -1 => Act::Menu,
                1 if board.open + 1 < board.decks => Act::Deck(board.open + 1),
                1 if board.all_decks => Act::AllDecks,
                1 => Act::NewDeck,
                _ if rows == 1 => go(Place::default(), board, cells),
                _ => Act::Nothing,
            };
        }
        Spot::AllDecks => {
            return match across {
                -1 => Act::Deck(board.open),
                1 => Act::NewDeck,
                _ if rows == 1 => go(Place::default(), board, cells),
                _ => Act::Nothing,
            };
        }
        Spot::NewDeck => {
            return match across {
                -1 if board.all_decks => Act::AllDecks,
                -1 if board.decks > 0 => Act::Deck(board.open),
                -1 => Act::Menu,
                _ if rows == 1 => go(Place::default(), board, cells),
                _ => Act::Nothing,
            };
        }
        Spot::Undo => {
            return match way {
                (0, -1) => Act::Menu,
                (-1, 0) => cells
                    .last_read()
                    .map_or_else(|| go(cells.add, board, cells), Act::Cell),
                _ => Act::Nothing,
            };
        }
        Spot::Column | Spot::Elsewhere => return Act::Nothing,
    };
    match way {
        (0, -1) if at.column == 0 => Act::Menu,
        (0, -1) => go(Place::new(at.row, at.column - 1), board, cells),
        (0, _) if at.column + size.wide >= cells.columns as u32 => Act::Nothing,
        (0, _) => go(Place::new(at.row, at.column + size.wide), board, cells),
        (-1, _) if at.row > 0 => go(Place::new(at.row - 1, at.column), board, cells),
        (-1, _) if board.decks > 0 => Act::Deck(board.open),
        (1, _) if at.row + size.high < cells.rows => {
            go(Place::new(at.row + size.high, at.column), board, cells)
        }
        (1, _) if board.undo => Act::Undo,
        _ => Act::Nothing,
    }
}

/// Shift or Alt with an arrow: a button moves in the grid, a deck along the row.
fn moved(spot: Spot, way: (i32, i32), board: &Board) -> Act {
    match spot {
        Spot::Tab => match way {
            (0, -1) if board.open > 0 => Act::MoveDeck(board.open, board.open - 1),
            (0, 1) if board.open + 1 < board.decks => Act::MoveDeck(board.open, board.open + 1),
            _ => Act::Nothing,
        },
        Spot::Cell(from) if from < board.buttons => Act::Step(from, way.0, way.1),
        _ => Act::Nothing,
    }
}

#[cfg(test)]
#[path = "keys_tests.rs"]
mod tests;
