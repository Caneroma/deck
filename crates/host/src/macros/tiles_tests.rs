//! The rules of the tiles: four columns of square tiles, a button takes one, two
//! or four of them, what is in the way of a moved tile moves and nothing else,
//! and nothing overlaps, is lost or leaves the row.

use super::*;
use crate::macros::MacroRegistry;

fn at(row: u32, column: u32) -> Place {
    Place::new(row, column)
}

fn size(wide: u32, high: u32) -> Size {
    Size::new(wide, high)
}

fn tile(size: Size, stored: Option<Place>) -> Tile {
    Tile { size, stored }
}

fn loose(sizes: &[Size]) -> Vec<Tile> {
    sizes.iter().map(|&size| tile(size, None)).collect()
}

/// A button of the file read as the host reads it, with no place.
fn definition(body: &str) -> MacroDefinition {
    let text = format!("[[macros]]\nid = \"a\"\nlabel = \"A\"\n{body}");
    MacroRegistry::from_toml(&text)
        .expect("valid macros")
        .macros()[0]
        .clone()
}

fn pressed() -> MacroDefinition {
    definition("command = \"app\"\n")
}

fn level() -> MacroDefinition {
    definition("kind = \"level\"\n[macros.level]\nof = \"pc\"\nhow = \"wheel\"\n")
}

fn few(outputs: usize) -> MacroDefinition {
    let mut body = String::from("kind = \"few\"\n[macros.few]\noutputs = [\n");
    for number in 1..=outputs {
        body.push_str(&format!(
            "{{ name = \"alsa_output.card\", port = \"port-{number}\", label = \"Out {number}\", icon = \":speaker-high\" }},\n"
        ));
    }
    body.push_str("]\n");
    definition(&body)
}

// --- a deck's tiles -----------------------------------------------------------

fn placed(body: &str) -> MacroDefinition {
    definition(&format!("command = \"app\"\n[macros.place]\n{body}\n"))
}

fn stored(tiles: &[Tile]) -> Vec<Option<Place>> {
    tiles.iter().map(|tile| tile.stored).collect()
}

#[test]
fn a_deck_with_an_at_uses_the_at_and_ignores_the_old_places() {
    let deck = [
        placed("at = [0, 2]\ntablet = [3, 3]"),
        placed("phone = [2, 1]"),
        pressed(),
    ];
    assert_eq!(stored(&deck_tiles(&deck)), [Some(at(0, 2)), None, None]);
}

#[test]
fn a_deck_with_tablet_places_uses_them_and_one_with_phone_places_keeps_them() {
    let tablet = [placed("tablet = [3, 3]"), pressed()];
    assert_eq!(stored(&deck_tiles(&tablet)), [Some(at(3, 3)), None]);
    let phone = [placed("phone = [2, 1]"), pressed()];
    assert_eq!(stored(&deck_tiles(&phone)), [Some(at(2, 1)), None]);
}

#[test]
fn a_deck_nobody_arranged_stores_nothing_and_each_tile_has_its_button_size() {
    let deck = [pressed(), level(), few(3)];
    let tiles = deck_tiles(&deck);
    assert_eq!(stored(&tiles), [None, None, None]);
    let sizes: Vec<Size> = tiles.iter().map(|tile| tile.size).collect();
    assert_eq!(sizes, [size(1, 1), size(2, 1), size(3, 1)]);
}

// --- sizes -------------------------------------------------------------------

#[test]
fn a_pressed_button_has_three_sizes_and_its_normal_one_first() {
    assert_eq!(sizes_for(&pressed()), [size(1, 1), size(2, 1), size(2, 2)]);
    assert_eq!(size_of(&pressed()), size(1, 1));
}

#[test]
fn a_level_is_two_wide_only() {
    assert_eq!(sizes_for(&level()), [size(2, 1)]);
    assert_eq!(size_of(&level()), size(2, 1));
}

#[test]
fn one_of_a_few_has_one_size_only_as_wide_as_its_outputs_and_one_high() {
    assert_eq!(sizes_for(&few(2)), [size(2, 1)]);
    assert_eq!(size_of(&few(3)), size(3, 1));
    assert_eq!(size_of(&few(4)), size(4, 1));
}

#[test]
fn a_written_size_counts_only_when_it_is_one_of_its_sizes() {
    let mut big = pressed();
    big.place.size = Some(size(2, 2));
    assert_eq!(size_of(&big), size(2, 2));
    let mut other = pressed();
    other.place.size = Some(size(4, 1));
    assert_eq!(size_of(&other), size(1, 1), "a pressed button has no 4x1");
    let mut wheel = level();
    wheel.place.size = Some(size(1, 1));
    assert_eq!(size_of(&wheel), size(2, 1), "a level is 2x1 only");
    let mut outputs = few(3);
    outputs.place.size = Some(size(1, 1));
    assert_eq!(size_of(&outputs), size(3, 1), "one of a few is 3x1 only");
}

// --- filling and arranging ---------------------------------------------------

#[test]
fn unarranged_tiles_fill_in_reading_order_each_after_the_one_before() {
    let places = arrange(&loose(&[size(1, 1), size(1, 1), size(2, 2), size(1, 1)]));
    assert_eq!(places, [at(0, 0), at(0, 1), at(0, 2), at(1, 0)]);
}

#[test]
fn a_gap_stays_when_a_big_tile_does_not_fit_the_end_of_its_row() {
    // The two by two goes to row 1; the place above it, column 3, stays empty
    // because nothing after the two by two may go back before it.
    let sizes = [size(1, 1), size(1, 1), size(1, 1), size(2, 2), size(1, 1)];
    assert_eq!(
        arrange(&loose(&sizes)),
        [at(0, 0), at(0, 1), at(0, 2), at(1, 0), at(1, 2)]
    );
}

#[test]
fn stored_places_keep_their_places_and_the_rest_fill_round_them() {
    let tiles = [
        tile(size(1, 1), Some(at(3, 2))),
        tile(size(1, 1), Some(at(0, 1))),
        tile(size(2, 1), None),
        tile(size(1, 1), None),
    ];
    assert_eq!(arrange(&tiles), [at(3, 2), at(0, 1), at(0, 2), at(0, 0)]);
}

#[test]
fn a_place_that_cannot_be_taken_goes_after_the_last_tile_of_its_row() {
    let tiles = [
        tile(size(1, 1), Some(at(1, 0))),
        tile(size(1, 1), Some(at(1, 0))),
        tile(size(2, 1), Some(at(2, 2))),
        tile(size(1, 1), Some(at(100, 0))),
    ];
    // The second one is taken already: after the first in its row. The last one
    // lies past the last row: the first free place.
    assert_eq!(arrange(&tiles), [at(1, 0), at(1, 1), at(2, 2), at(0, 0)]);
}

#[test]
fn two_by_two_never_leaves_the_row() {
    // Stored at column 3, it would stick out to the right: it goes to the first free place.
    let alone = [tile(size(2, 2), Some(at(0, 3)))];
    assert_eq!(arrange(&alone), [at(0, 0)]);
    assert_eq!(landing(at(0, 3), size(2, 2)), at(0, 2));
    assert_eq!(landing(at(0, 3), size(4, 1)), at(0, 0));
}

#[test]
fn a_wide_thing_let_go_in_the_last_column_moves_one_to_the_left() {
    assert_eq!(landing(at(1, 3), size(2, 1)), at(1, 2));
    assert_eq!(landing(at(200, 0), size(1, 1)), at(LAST_ROW, 0));
    assert_eq!(
        landing(at(99, 0), size(1, 2)),
        at(98, 0),
        "two high stays in the grid"
    );
    // Let go over the last two columns of a row with a neighbour there: it lands
    // at column 2 and the neighbour goes to the next row.
    let after = dropped(
        &[size(2, 1), size(1, 1)],
        &[at(0, 0), at(1, 2)],
        0,
        at(1, 3),
    );
    assert_eq!(after, [at(1, 2), at(2, 0)]);
}

// --- moving and resizing -----------------------------------------------------

#[test]
fn a_big_button_moves_only_what_is_in_its_way() {
    let sizes = [size(1, 1); 5];
    let places = [at(0, 0), at(0, 1), at(0, 2), at(0, 3), at(1, 3)];
    // The first one grows to two by two: only the one at (0,1) is in its way.
    assert_eq!(
        resized(&sizes, &places, 0, size(2, 2)),
        [at(0, 0), at(1, 2), at(0, 2), at(0, 3), at(1, 3)]
    );
}

#[test]
fn a_gap_stays() {
    // Two tiles with a gap between them: moving one next to the other leaves the
    // gap where it was, and nothing is moved that is not in the way.
    let sizes = [size(1, 1), size(1, 1)];
    let places = [at(0, 0), at(0, 2)];
    assert_eq!(dropped(&sizes, &places, 0, at(0, 1)), [at(0, 1), at(0, 2)]);
    assert_eq!(dropped(&sizes, &places, 0, at(3, 0)), [at(3, 0), at(0, 2)]);
}

#[test]
fn a_dropped_tile_gets_the_place_and_what_stood_there_goes_after_it() {
    let sizes = [size(1, 1); 3];
    let places = [at(0, 0), at(0, 1), at(0, 2)];
    // Onto a free place far below: the others stay.
    assert_eq!(
        dropped(&sizes, &places, 0, at(4, 2)),
        [at(4, 2), at(0, 1), at(0, 2)]
    );
    // Onto the second: that one goes to the first free place after it.
    assert_eq!(
        dropped(&sizes, &places, 0, at(0, 1)),
        [at(0, 1), at(0, 3), at(0, 2)]
    );
}

#[test]
fn first_free_is_the_first_place_the_whole_size_fits() {
    let sizes = [size(1, 1), size(2, 1)];
    let places = [at(0, 0), at(0, 1)];
    // Columns 0 to 2 of row 0 are taken: the two by two goes to row 1.
    assert_eq!(first_free(&sizes, &places, size(2, 2)), at(1, 0));
    assert_eq!(first_free(&sizes, &places, size(1, 1)), at(0, 3));
}

#[test]
fn two_things_of_one_size_change_places_when_one_is_moved_onto_the_other() {
    let sizes = [size(1, 1), size(1, 1)];
    let places = [at(0, 0), at(1, 0)];
    assert_eq!(
        stepped(&sizes, &places, 0, 1, 0),
        Some(vec![at(1, 0), at(0, 0)])
    );
}

#[test]
fn side_by_side_in_one_row_and_equally_high_they_change_sides() {
    let sizes = [size(1, 1), size(1, 1)];
    let places = [at(0, 0), at(0, 1)];
    assert_eq!(
        stepped(&sizes, &places, 0, 0, 1),
        Some(vec![at(0, 1), at(0, 0)])
    );
    // A wide one beside a narrow one: the narrow one goes to the left.
    let sizes = [size(2, 1), size(1, 1)];
    let places = [at(0, 0), at(0, 2)];
    assert_eq!(
        stepped(&sizes, &places, 0, 0, 1),
        Some(vec![at(0, 1), at(0, 0)])
    );
}

#[test]
fn a_step_into_a_gap_just_moves_and_a_step_off_the_grid_does_nothing() {
    let sizes = [size(1, 1)];
    assert_eq!(stepped(&sizes, &[at(0, 0)], 0, 1, 0), Some(vec![at(1, 0)]));
    assert_eq!(stepped(&sizes, &[at(0, 0)], 0, -1, 0), None);
    assert_eq!(stepped(&sizes, &[at(0, 0)], 0, 0, -1), None);
    let wide = [size(2, 1)];
    assert_eq!(
        stepped(&wide, &[at(0, 2)], 0, 0, 1),
        None,
        "it would leave the row"
    );
}

#[test]
fn a_tile_stepped_out_of_its_way_moves_only_what_it_is_on() {
    let sizes = [size(2, 2), size(1, 1), size(1, 1)];
    let places = [at(0, 0), at(0, 2), at(2, 0)];
    // Down by one: the two by two covers rows 1 and 2, so the one at (2,0) is in its way.
    let after = stepped(&sizes, &places, 0, 1, 0).expect("on the grid");
    assert_eq!(after[1], at(0, 2), "not in the way: stays");
    assert_ne!(after[2], at(2, 0));
}

// --- random decks --------------------------------------------------------------

/// A plain generator of numbers, so that the decks are the same on every run.
struct Numbers(u64);

impl Numbers {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % limit
    }

    fn size(&mut self) -> Size {
        size(1 + self.below(4) as u32, 1 + self.below(2) as u32)
    }
}

fn assert_apart(sizes: &[Size], places: &[Place], what: &str) {
    assert_eq!(sizes.len(), places.len(), "nothing is lost: {what}");
    let mut seen = HashSet::new();
    for (size, place) in sizes.iter().zip(places) {
        assert!(
            place.column + size.wide <= COLUMNS as u32,
            "inside its row: {what}"
        );
        assert!(place.row + size.high <= LAST_ROW + 1, "on the grid: {what}");
        for row in place.row..place.row + size.high {
            for column in place.column..place.column + size.wide {
                assert!(seen.insert((row, column)), "two overlap: {what}");
            }
        }
    }
}

#[test]
fn nothing_overlaps_whatever_is_stored() {
    let mut numbers = Numbers(7);
    for _ in 0..3000 {
        let count = 1 + numbers.below(12) as usize;
        let tiles: Vec<Tile> = (0..count)
            .map(|_| {
                let stored = (numbers.below(4) > 0)
                    .then(|| at(numbers.below(6) as u32, numbers.below(5) as u32));
                tile(numbers.size(), stored)
            })
            .collect();
        let sizes: Vec<Size> = tiles.iter().map(|t| t.size).collect();
        let places = arrange(&tiles);
        assert_apart(&sizes, &places, &format!("{tiles:?}"));

        let moved = numbers.below(count as u64) as usize;
        let to = at(numbers.below(7) as u32, numbers.below(5) as u32);
        let after = dropped(&sizes, &places, moved, to);
        assert_apart(
            &sizes,
            &after,
            &format!("dropped {places:?} {moved} {to:?}"),
        );

        let grown = numbers.size();
        let resize = resized(&sizes, &places, moved, grown);
        let mut grown_sizes = sizes.clone();
        grown_sizes[moved] = grown;
        assert_apart(
            &grown_sizes,
            &resize,
            &format!("resized {places:?} {moved}"),
        );

        for rows in -1..=1 {
            for across in -1..=1 {
                if let Some(after) = stepped(&sizes, &places, moved, rows, across) {
                    assert_apart(&sizes, &after, &format!("step {places:?} {moved}"));
                }
            }
        }
    }
}
