//! Where each button of a deck stands. A deck is one arrangement of square tiles
//! in four columns (`tiles`), written as `at` and `size` in the optional table
//! `[macros.place]`, counted from 0. The older `phone` and `tablet` places are
//! still read, and told to the devices as they are; the window writes `at`.

use deck_protocol::GridPlace;
use toml::{Table, Value};

use super::MacroDefinition;
use super::tiles::{self, Size};

/// The last row something can be put in.
pub const LAST_ROW: u32 = 99;

/// A row and a column, from 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Place {
    pub row: u32,
    pub column: u32,
}

impl Place {
    pub fn new(row: u32, column: u32) -> Self {
        Self { row, column }
    }

    fn wire(self) -> GridPlace {
        GridPlace {
            row: self.row,
            column: self.column,
        }
    }
}

/// The places a button has in the file: the old `phone` and `tablet` (read and told as
/// they are), and `at` and `size` (the tiles). None: not put anywhere.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Placed {
    pub phone: Option<Place>,
    pub tablet: Option<Place>,
    /// Where the button stands in the tile arrangement (`tiles`).
    pub at: Option<Place>,
    /// The size written for the button, when it is not its normal one.
    pub size: Option<Size>,
}

impl Placed {
    pub fn is_empty(&self) -> bool {
        self.phone.is_none() && self.tablet.is_none() && self.at.is_none() && self.size.is_none()
    }
}

/// A button that comes back to its deck keeps its place when nothing of the deck
/// stands there now; else the place is forgotten, as is one outside the grid.
pub(super) fn keep_where_free(button: &mut MacroDefinition, others: &[MacroDefinition]) {
    if let Some(at) = button.place.at {
        let deck = tiles::deck_tiles(others.iter().filter(|d| d.group == button.group));
        if !tiles::fits(&deck, at, tiles::size_of(button)) {
            button.place.at = None;
        }
    }
}

/// Writes into what the devices are told where every button stands and how many
/// tiles it takes. A deck is the buttons of one group (the ungrouped ones are a
/// deck too) and every deck is arranged, arranged by hand or not. `place` and
/// `tablet_place` carry the same place; `phone_place` is not sent. `told` is in
/// the order of `definitions`.
pub(super) fn tell(definitions: &[MacroDefinition], told: &mut [deck_protocol::Macro]) {
    let mut decks: Vec<&str> = Vec::new();
    for definition in definitions {
        let group = definition.group.as_str();
        if !decks.contains(&group) {
            decks.push(group);
        }
    }
    for deck in decks {
        let members: Vec<usize> = (0..definitions.len())
            .filter(|&index| definitions[index].group == deck)
            .collect();
        let tiles = tiles::deck_tiles(members.iter().map(|&index| &definitions[index]));
        for (&index, (at, tile)) in members
            .iter()
            .zip(tiles::arrange(&tiles).iter().zip(&tiles))
        {
            told[index].place = Some(at.wire());
            told[index].tablet_place = Some(at.wire());
            told[index].wide = tile.size.wide;
            told[index].high = tile.size.high;
        }
    }
}

/// The table `[macros.place]` as the file has it.
pub(super) fn parse(table: &Table) -> Result<Placed, String> {
    if let Some(key) = table
        .keys()
        .find(|key| !matches!(key.as_str(), "phone" | "tablet" | "at" | "size"))
    {
        return Err(format!("unknown field 'place.{key}'"));
    }
    let place = |key: &str| -> Result<Option<Place>, String> {
        let Some(value) = table.get(key) else {
            return Ok(None);
        };
        match value.as_array().map(Vec::as_slice) {
            Some([row, column]) => whole(row).zip(whole(column)),
            _ => None,
        }
        .map(|(row, column)| Some(Place::new(row, column)))
        .ok_or_else(|| format!("field 'place.{key}' must be a row and a column, such as [0, 2]"))
    };
    let size = match table.get("size") {
        None => None,
        Some(value) => match value.as_array().map(Vec::as_slice) {
            Some([wide, high]) => whole(wide)
                .zip(whole(high))
                .filter(|(wide, high)| (1..=4).contains(wide) && (1..=2).contains(high))
                .map(|(wide, high)| Size::new(wide, high)),
            _ => None,
        }
        .map(Some)
        .ok_or_else(|| {
            "field 'place.size' must be a width of 1 to 4 and a height of 1 to 2, such as [2, 2]"
                .to_string()
        })?,
    };
    Ok(Placed {
        phone: place("phone")?,
        tablet: place("tablet")?,
        at: place("at")?,
        size,
    })
}

fn whole(value: &Value) -> Option<u32> {
    u32::try_from(value.as_integer()?).ok()
}

/// The lines of the table, as the file writes them.
pub(super) fn lines(placed: &Placed) -> Vec<(&'static str, String)> {
    let pair = |row: u32, column: u32| format!("[{row}, {column}]");
    let at = placed.at.map(|at| ("at", pair(at.row, at.column)));
    let size = placed.size.map(|size| ("size", pair(size.wide, size.high)));
    let phone = placed.phone.map(|at| ("phone", pair(at.row, at.column)));
    let tablet = placed.tablet.map(|at| ("tablet", pair(at.row, at.column)));
    [at, size, phone, tablet].into_iter().flatten().collect()
}

#[cfg(test)]
#[path = "places_tests.rs"]
mod tests;
