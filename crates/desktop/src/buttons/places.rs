//! The deck's grid as the window draws it: the buttons of the open deck where the
//! host's rules put them (`deck_host::macros::tiles`), the Add place, the free
//! places around them, and the tiles in points. A tile is a square, a quarter of
//! the tray's room less the gaps, at most `TILE_MAX`; the deck stands in the
//! middle when there is room left. Pure.

use deck_host::macros::places::Place;
use deck_host::macros::tiles::{self, COLUMNS, Size, Tile};

use super::model::{CELL_GAP, Cell};

/// The most a tile is, in points, in the PC window.
pub const TILE_MAX: f32 = 128.0;
/// The rows a phone shows at once, with the music bar open.
pub const PHONE_ROWS: u32 = 4;

/// What stands where in the grid as it is drawn.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cells {
    /// The place and the size of each button, in the file's order.
    pub places: Vec<Place>,
    pub sizes: Vec<Size>,
    /// Where the next new button goes.
    pub add: Place,
    pub columns: usize,
    /// The rows drawn: one empty row is always there under the last one.
    pub rows: u32,
}

/// Where a new button of one tile would go among `tiles`.
fn next_of(tiles: &[Tile]) -> Place {
    let mut with_new = tiles.to_vec();
    with_new.push(Tile {
        size: Size::new(1, 1),
        stored: None,
    });
    tiles::arrange(&with_new)
        .last()
        .copied()
        .unwrap_or_default()
}

impl Cells {
    pub fn of(tiles: &[Tile]) -> Self {
        Self::at(
            tiles::arrange(tiles),
            tiles.iter().map(|tile| tile.size).collect(),
            next_of(tiles),
        )
    }

    /// The grid with its buttons at `places`, as they are while one is dragged.
    pub fn at(places: Vec<Place>, sizes: Vec<Size>, add: Place) -> Self {
        let bottom = places
            .iter()
            .zip(&sizes)
            .map(|(place, size)| place.row + size.high)
            .max();
        // Under the last button one empty row; without a button the row of Add and one more.
        let rows = bottom.unwrap_or(0).max(add.row + 1) + u32::from(bottom.is_some());
        Self {
            rows: rows.max(2),
            places,
            sizes,
            add,
            columns: COLUMNS,
        }
    }

    /// The button that covers `place`.
    pub fn thing_at(&self, place: Place) -> Option<usize> {
        self.places.iter().zip(&self.sizes).position(|(at, size)| {
            at.row <= place.row
                && place.row < at.row + size.high
                && at.column <= place.column
                && place.column < at.column + size.wide
        })
    }

    /// Every place without a button, row by row, the Add place left out.
    pub fn free(&self) -> Vec<Place> {
        (0..self.rows)
            .flat_map(|row| (0..self.columns as u32).map(move |column| Place::new(row, column)))
            .filter(|place| *place != self.add && self.thing_at(*place).is_none())
            .collect()
    }

    /// The button that comes first (or last) as the grid is read.
    pub fn first_read(&self) -> Option<usize> {
        (0..self.places.len()).min_by_key(|&index| self.places[index])
    }

    pub fn last_read(&self) -> Option<usize> {
        (0..self.places.len()).max_by_key(|&index| self.places[index])
    }
}

/// The side of a tile in a tray `width` points wide.
pub fn side(width: f32) -> f32 {
    let columns = COLUMNS as f32;
    ((width - (columns - 1.0) * CELL_GAP) / columns).clamp(0.0, TILE_MAX)
}

/// The width of the deck: its tiles and the gaps between them.
pub fn grid_width(width: f32) -> f32 {
    let columns = COLUMNS as f32;
    columns * side(width) + (columns - 1.0) * CELL_GAP
}

/// The room left of the deck when it is narrower than the tray: it stands in the middle.
pub fn left(width: f32) -> f32 {
    ((width - grid_width(width)) / 2.0).max(0.0)
}

/// The distance from one row to the next.
fn pitch(width: f32) -> f32 {
    side(width) + CELL_GAP
}

/// The height of the dashed line under the fourth row: the middle of the gap below it.
pub fn phone_line(width: f32) -> f32 {
    PHONE_ROWS as f32 * pitch(width) - CELL_GAP / 2.0
}

/// The rectangle of a button of `size` at `place`: the gaps between its tiles are
/// part of it.
pub fn cell(place: Place, size: Size, width: f32) -> Cell {
    let (one, pitch) = (side(width), pitch(width));
    let wide = size.wide.max(1) as f32;
    let high = size.high.max(1) as f32;
    Cell {
        x: left(width) + place.column as f32 * pitch,
        y: place.row as f32 * pitch,
        w: wide * one + (wide - 1.0) * CELL_GAP,
        h: high * one + (high - 1.0) * CELL_GAP,
    }
}

/// The place under the point `x`, `y` of the grid.
pub fn place_under(x: f32, y: f32, width: f32) -> Place {
    let pitch = pitch(width);
    let column = ((x - left(width)) / pitch).floor().max(0.0) as u32;
    let row = (y / pitch).floor().max(0.0) as u32;
    Place::new(row, column.min(COLUMNS as u32 - 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thing(size: Size, stored: Option<Place>) -> Tile {
        Tile { size, stored }
    }

    /// The tray's room in a window of 1200 x 760: four tiles and three gaps.
    const ROOM: f32 = 548.0;

    #[test]
    fn one_empty_row_is_under_the_last_button_and_add_is_where_a_new_one_goes() {
        let one = Size::new(1, 1);
        let flow = Cells::of(&[
            thing(one, None),
            thing(Size::new(2, 1), None),
            thing(Size::new(2, 1), None),
        ]);
        // The second wheel starts the next row; a new button goes after it.
        assert_eq!(flow.add, Place::new(1, 2));
        assert_eq!(flow.rows, 3);
        let gaps = Cells::of(&[thing(one, Some(Place::new(2, 1)))]);
        assert_eq!(gaps.add, Place::new(0, 0));
        assert_eq!(gaps.rows, 4);
        assert_eq!(
            gaps.free().len(),
            4 * 4 - 2,
            "four rows of four, less the button and Add"
        );
        assert_eq!(Cells::of(&[]).rows, 2);
    }

    #[test]
    fn a_tall_button_has_one_empty_row_under_its_last_row() {
        let cells = Cells::of(&[thing(Size::new(2, 2), Some(Place::new(0, 0)))]);
        assert_eq!(cells.rows, 3, "two rows of the button and one empty");
        assert_eq!(cells.thing_at(Place::new(1, 1)), Some(0));
        assert_eq!(
            cells.free().len(),
            12 - 4 - 1,
            "the button and Add are not free"
        );
    }

    #[test]
    fn a_tile_is_a_square_of_128_in_the_window_and_smaller_in_a_narrower_one() {
        assert_eq!(side(ROOM), 128.0);
        assert_eq!(side(2000.0), TILE_MAX, "never more than 128");
        assert_eq!(side(400.0), 91.0);
    }

    #[test]
    fn a_big_button_covers_its_tiles_and_the_gaps_between_them() {
        let wide = cell(Place::new(1, 1), Size::new(2, 2), ROOM);
        assert_eq!((wide.x, wide.y), (140.0, 140.0));
        assert_eq!((wide.w, wide.h), (268.0, 268.0));
        let one = cell(Place::new(0, 3), Size::new(1, 1), ROOM);
        assert_eq!((one.x, one.w, one.h), (420.0, 128.0, 128.0));
    }

    #[test]
    fn the_deck_stands_in_the_middle_when_there_is_room_left() {
        assert_eq!(left(ROOM), 0.0);
        assert_eq!(left(600.0), 26.0);
        assert_eq!(cell(Place::new(0, 0), Size::new(1, 1), 600.0).x, 26.0);
    }

    #[test]
    fn the_dashed_line_lies_in_the_gap_under_the_fourth_row() {
        let line = phone_line(ROOM);
        // The fourth row ends at 3 * 140 + 128 and the fifth starts at 560.
        assert_eq!(line, 554.0);
        assert!(line > 3.0 * 140.0 + 128.0 && line < 4.0 * 140.0);
    }

    #[test]
    fn a_point_is_in_the_place_it_is_drawn_in() {
        assert_eq!(place_under(230.0, 150.0, ROOM), Place::new(1, 1));
        assert_eq!(place_under(-5.0, -5.0, ROOM), Place::new(0, 0));
        assert_eq!(place_under(700.0, 0.0, ROOM), Place::new(0, 3));
        assert_eq!(
            place_under(30.0, 0.0, 600.0),
            Place::new(0, 0),
            "in the room left"
        );
    }
}
