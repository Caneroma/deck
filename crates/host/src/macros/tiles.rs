//! The rules of the tiles. A deck is a grid of square tiles, four in a row on
//! every device. A button takes one tile, two side by side or a two-by-two
//! block; a level two wide; one of a few one tile high with one tile for each
//! output. Nothing overlaps, nothing is lost, nothing leaves the row or goes past
//! the last row. Pure: no file, no window, no device. The places and the last row
//! are the ones of `places`.

use std::collections::HashSet;

use super::MacroDefinition;
use super::places::{LAST_ROW, Place, Placed};
use super::registry::MacroKind;

/// Tiles in a row, on every device.
pub const COLUMNS: usize = 4;

/// How many tiles a thing takes: `wide` across and `high` down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Size {
    pub wide: u32,
    pub high: u32,
}

impl Size {
    pub const fn new(wide: u32, high: u32) -> Self {
        Self { wide, high }
    }

    /// At least one tile each way, at most a row across.
    fn norm(self) -> Self {
        Self {
            wide: self.wide.clamp(1, COLUMNS as u32),
            high: self.high.max(1),
        }
    }
}

/// One thing of a deck as it is arranged: its size, and where it was put, if it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tile {
    pub size: Size,
    pub stored: Option<Place>,
}

/// What counts for one deck: a place written with `at` counts when any button of
/// the deck has one; else the tablet's places when any has one; else the phone's
/// (same rows and columns); else nothing is stored and the deck fills in order.
pub fn deck_tiles<'a>(members: impl IntoIterator<Item = &'a MacroDefinition>) -> Vec<Tile> {
    let members: Vec<&MacroDefinition> = members.into_iter().collect();
    let pick: fn(&Placed) -> Option<Place> = if members.iter().any(|m| m.place.at.is_some()) {
        |placed| placed.at
    } else if members.iter().any(|m| m.place.tablet.is_some()) {
        |placed| placed.tablet
    } else if members.iter().any(|m| m.place.phone.is_some()) {
        |placed| placed.phone
    } else {
        |_| None
    };
    members
        .iter()
        .map(|member| Tile {
            size: size_of(member),
            stored: pick(&member.place),
        })
        .collect()
}

/// Whether a thing of `size` may stand at `at` in a deck of `tiles`, as they are
/// arranged now: inside the grid, and no other thing in its way. A deck nobody
/// arranged leaves any place inside the grid free.
pub fn fits(tiles: &[Tile], at: Place, size: Size) -> bool {
    let size = size.norm();
    if !in_grid(at, size) {
        return false;
    }
    if !arranged(tiles) {
        return true;
    }
    let places = arrange(tiles);
    tiles
        .iter()
        .zip(&places)
        .all(|(tile, place)| !overlaps(*place, tile.size.norm(), at, size))
}

/// The sizes a button can have. The first is its normal size.
pub fn sizes_for(definition: &MacroDefinition) -> Vec<Size> {
    match definition.kind {
        MacroKind::Level => vec![Size::new(2, 1)],
        MacroKind::Music => vec![Size::new(4, 2)],
        MacroKind::Limits => vec![Size::new(2, 1)],
        MacroKind::Timer => vec![Size::new(1, 1)],
        // As wide as it has outputs: narrower would squeeze its parts.
        MacroKind::Few => {
            let outputs = definition
                .few
                .as_ref()
                .map_or(1, |few| few.outputs.len())
                .clamp(1, COLUMNS) as u32;
            vec![Size::new(outputs, 1)]
        }
        _ => vec![Size::new(1, 1), Size::new(2, 1), Size::new(2, 2)],
    }
}

/// The size a button has: the one written for it when that is one of its sizes,
/// else its normal one.
pub fn size_of(definition: &MacroDefinition) -> Size {
    let sizes = sizes_for(definition);
    match definition.place.size {
        Some(size) if sizes.contains(&size) => size,
        _ => sizes[0],
    }
}

/// The tiles taken, by row and column.
#[derive(Default)]
struct Taken(HashSet<(u32, u32)>);

impl Taken {
    fn cells(at: Place, size: Size) -> impl Iterator<Item = (u32, u32)> {
        (at.row..at.row + size.high).flat_map(move |row| {
            (at.column..at.column + size.wide).map(move |column| (row, column))
        })
    }

    fn free(&self, at: Place, size: Size) -> bool {
        Self::cells(at, size).all(|cell| !self.0.contains(&cell))
    }

    fn take(&mut self, at: Place, size: Size) {
        self.0.extend(Self::cells(at, size));
    }

    /// The first place from `from` on, row by row, where the whole size is free.
    /// Never before `from`; rows past the last one are not checked here.
    fn first(&self, from: Place, size: Size) -> Place {
        let mut at = from;
        loop {
            if at.column + size.wide > COLUMNS as u32 {
                at = Place::new(at.row + 1, 0);
                continue;
            }
            if self.free(at, size) {
                return at;
            }
            at.column += 1;
        }
    }

    /// The place right after the last tile of `row`.
    fn end_of(&self, row: u32) -> Place {
        let column = self
            .0
            .iter()
            .filter(|(of, _)| *of == row)
            .map(|(_, column)| column + 1)
            .max()
            .unwrap_or(0);
        Place::new(row, column)
    }
}

/// Whether a thing of `size` at `at` lies inside the grid: its row and its
/// columns, and no lower than the last row.
fn in_grid(at: Place, size: Size) -> bool {
    at.column.saturating_add(size.wide) <= COLUMNS as u32
        && at.row.saturating_add(size.high) <= LAST_ROW + 1
}

fn overlaps(a: Place, a_size: Size, b: Place, b_size: Size) -> bool {
    a.row < b.row + b_size.high
        && b.row < a.row + a_size.high
        && a.column < b.column + b_size.wide
        && b.column < a.column + a_size.wide
}

fn arranged(tiles: &[Tile]) -> bool {
    tiles.iter().any(|tile| tile.stored.is_some())
}

/// The place of every tile of a deck, in the order given. Without a single
/// stored place they fill in reading order, each after the one before it. Else
/// each stored place is kept when it fits and is free; one that does not goes to
/// the first free place after the last tile of its row, then anywhere after.
/// Tiles without a place get the first free one. Nothing overlaps, nothing is lost.
pub fn arrange(tiles: &[Tile]) -> Vec<Place> {
    let tiles: Vec<Tile> = tiles
        .iter()
        .map(|tile| Tile {
            size: tile.size.norm(),
            ..*tile
        })
        .collect();
    let mut taken = Taken::default();
    if !arranged(&tiles) {
        let mut previous = Place::default();
        return tiles
            .iter()
            .map(|tile| {
                let at = taken.first(previous, tile.size);
                taken.take(at, tile.size);
                previous = at;
                at
            })
            .collect();
    }
    let mut places: Vec<Option<Place>> = tiles
        .iter()
        .map(|tile| {
            let at = tile.stored?;
            (in_grid(at, tile.size) && taken.free(at, tile.size)).then(|| {
                taken.take(at, tile.size);
                at
            })
        })
        .collect();
    for (tile, place) in tiles.iter().zip(&mut places) {
        if place.is_some() {
            continue;
        }
        let from = match tile.stored {
            Some(at) if at.row <= LAST_ROW => taken.end_of(at.row),
            _ => Place::default(),
        };
        let at = taken.first(from, tile.size);
        taken.take(at, tile.size);
        *place = Some(at);
    }
    places.into_iter().flatten().collect()
}

/// The first free place for `size` in a deck whose things stand at `places` with `sizes`.
pub fn first_free(sizes: &[Size], places: &[Place], size: Size) -> Place {
    let mut taken = Taken::default();
    for (at, thing) in places.iter().zip(sizes) {
        taken.take(*at, thing.norm());
    }
    taken.first(Place::default(), size.norm())
}

/// Where a thing of `size` lands when it is let go over `at`: a wide one that
/// would leave the row moves to the left, nothing goes past the last row.
pub fn landing(at: Place, size: Size) -> Place {
    let size = size.norm();
    Place::new(
        at.row.min((LAST_ROW + 1).saturating_sub(size.high)),
        at.column.min(COLUMNS as u32 - size.wide),
    )
}

/// The places after the thing `moved` is let go at `to`: it gets the place
/// (`landing`), and what is in its way goes to the first free places after it.
/// Nothing else moves.
pub fn dropped(sizes: &[Size], places: &[Place], moved: usize, to: Place) -> Vec<Place> {
    let size = |index: usize| sizes[index].norm();
    let to = landing(to, size(moved));
    let mut after = places.to_vec();
    after[moved] = to;
    let mut taken = Taken::default();
    taken.take(to, size(moved));
    let mut displaced = Vec::new();
    for (index, at) in places.iter().enumerate() {
        if index == moved {
            continue;
        }
        if overlaps(*at, size(index), to, size(moved)) {
            displaced.push(index);
        } else {
            taken.take(*at, size(index));
        }
    }
    displaced.sort_by_key(|&index| places[index]);
    let next = Place::new(to.row, to.column + size(moved).wide);
    for index in displaced {
        let at = taken.first(next, size(index));
        taken.take(at, size(index));
        after[index] = at;
    }
    after
}

/// The places after the thing `moved` goes one tile left, right, up or down, as
/// `rows` and `columns_on` say. Beside a neighbour in the same row and equally
/// high they change sides; a thing of the same size exactly there changes places
/// with it; else it is let go there (`dropped`). None at the edge of the grid.
pub fn stepped(
    sizes: &[Size],
    places: &[Place],
    moved: usize,
    rows: i32,
    columns_on: i32,
) -> Option<Vec<Place>> {
    let size = |index: usize| sizes[index].norm();
    let from = places[moved];
    let row = from.row.checked_add_signed(rows)?;
    let column = from.column.checked_add_signed(columns_on)?;
    let to = Place::new(row, column);
    if !in_grid(to, size(moved)) {
        return None;
    }
    let there: Vec<usize> = (0..places.len())
        .filter(|&index| index != moved && overlaps(places[index], size(index), to, size(moved)))
        .collect();
    if let [other] = there[..] {
        let at = places[other];
        let mut after = places.to_vec();
        if rows == 0 && at.row == from.row && size(other).high == size(moved).high {
            let left = from.column.min(at.column);
            let (first, second) = if columns_on > 0 {
                (other, moved)
            } else {
                (moved, other)
            };
            after[first] = Place::new(row, left);
            after[second] = Place::new(row, left + size(first).wide);
            return Some(after);
        }
        if size(other) == size(moved) && at == to {
            after[moved] = at;
            after[other] = from;
            return Some(after);
        }
    }
    Some(dropped(sizes, places, moved, to))
}

/// The places after the thing `index` is given `size`: it keeps its place (moved
/// left if it would leave the row) and what is in its way goes to the next free
/// places. Nothing else moves.
pub fn resized(sizes: &[Size], places: &[Place], index: usize, size: Size) -> Vec<Place> {
    let mut sizes = sizes.to_vec();
    sizes[index] = size;
    dropped(&sizes, places, index, places[index])
}

#[cfg(test)]
#[path = "tiles_tests.rs"]
mod tests;
