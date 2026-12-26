//! The places a button has in the file: `phone` and `tablet` (read and told
//! as they are) and `at` and `size` (the tiles), and what a restored button keeps.

use super::*;
use crate::macros::MacroRegistry;
use crate::macros::tiles::Size;

fn at(row: u32, column: u32) -> Place {
    Place::new(row, column)
}

const DECK: &str = "[[macros]]\nid = \"wheel\"\nlabel = \"Wheel\"\ngroup = \"One\"\nkind = \"level\"\n[macros.level]\nof = \"pc\"\nhow = \"wheel\"\n\n\
[[macros]]\nid = \"app\"\nlabel = \"App\"\ngroup = \"One\"\ncommand = \"app\"\n[macros.place]\nphone = [2, 1]\n\n\
[[macros]]\nid = \"other\"\nlabel = \"Other\"\ngroup = \"Two\"\ncommand = \"app\"\n";

#[test]
fn places_are_read_from_the_file_and_written_back() {
    let registry = MacroRegistry::from_toml(DECK).expect("valid");
    let app = &registry.macros()[1];
    assert_eq!(app.place.phone, Some(at(2, 1)));
    assert_eq!(app.place.tablet, None);
    assert!(registry.macros()[0].place.is_empty());
    let written = crate::macros::writer::write_definitions(registry.macros());
    assert!(
        written.contains("[macros.place]\nphone = [2, 1]\n"),
        "{written}"
    );
    let again = MacroRegistry::from_toml(&written).expect("read back");
    assert_eq!(again.macros(), registry.macros());
}

#[test]
fn a_place_that_is_not_a_row_and_a_column_is_refused() {
    for bad in [
        "phone = [1]",
        "phone = [-1, 0]",
        "tablet = \"0 1\"",
        "desk = [0, 0]",
    ] {
        let text = format!(
            "[[macros]]\nid = \"a\"\nlabel = \"A\"\ncommand = \"app\"\n[macros.place]\n{bad}\n"
        );
        assert!(MacroRegistry::from_toml(&text).is_err(), "{bad}");
    }
}

/// The tile form: `at` and `size` beside the old places.
const TILE_FORM: &str = "[[macros]]\nid = \"app\"\nlabel = \"App\"\ncommand = \"app\"\n[macros.place]\nat = [1, 2]\nsize = [2, 2]\n\n\
[[macros]]\nid = \"other\"\nlabel = \"Other\"\ncommand = \"app\"\n[macros.place]\nat = [0, 0]\n";

#[test]
fn at_and_size_are_read_and_written_back() {
    let registry = MacroRegistry::from_toml(TILE_FORM).expect("valid");
    let app = &registry.macros()[0];
    assert_eq!(app.place.at, Some(at(1, 2)));
    assert_eq!(app.place.size, Some(Size::new(2, 2)));
    assert_eq!(app.place.phone, None);
    let written = crate::macros::writer::write_definitions(registry.macros());
    assert!(
        written.contains("[macros.place]\nat = [1, 2]\nsize = [2, 2]\n"),
        "{written}"
    );
    let again = MacroRegistry::from_toml(&written).expect("read back");
    assert_eq!(again.macros(), registry.macros());
}

#[test]
fn a_size_that_is_not_one_to_four_wide_and_one_to_two_high_is_refused() {
    for bad in [
        "size = [5, 1]",
        "size = [1, 3]",
        "size = [0, 1]",
        "size = [2]",
        "size = \"2 2\"",
    ] {
        let text = format!(
            "[[macros]]\nid = \"a\"\nlabel = \"A\"\ncommand = \"app\"\n[macros.place]\n{bad}\n"
        );
        let error = MacroRegistry::from_toml(&text).expect_err(bad).to_string();
        assert!(error.contains("place.size"), "{bad}: {error}");
    }
    let text =
        "[[macros]]\nid = \"a\"\nlabel = \"A\"\ncommand = \"app\"\n[macros.place]\nat = [1]\n";
    assert!(MacroRegistry::from_toml(text).is_err());
}

/// A button that comes back keeps its `at` only while the tiles of its deck
/// leave that place free, and the whole size fits in the four columns.
#[test]
fn a_restored_button_keeps_its_at_only_while_it_is_free() {
    let registry = MacroRegistry::from_toml(TILE_FORM).expect("valid");
    let others = &registry.macros()[1..];
    let mut back = registry.macros()[0].clone();
    back.place.at = Some(at(0, 0));
    keep_where_free(&mut back, others);
    assert_eq!(back.place.at, None, "the other stands there");
    back.place.at = Some(at(0, 2));
    keep_where_free(&mut back, others);
    assert_eq!(
        back.place.at,
        Some(at(0, 2)),
        "two by two at column 2 is free"
    );
    for outside in [at(0, 3), at(u32::MAX, 0)] {
        back.place.at = Some(outside);
        keep_where_free(&mut back, others);
        assert_eq!(back.place.at, None, "{outside:?}");
    }
}

/// Every button is told its place in the four columns and its size, also in a
/// deck nobody arranged; the phone's place is not sent any more.
#[test]
fn every_button_is_told_its_place_and_size_in_four_columns() {
    let told = MacroRegistry::from_toml(DECK).expect("valid").metadata();
    type Told = (Option<(u32, u32)>, u32, u32);
    let placed: Vec<Told> = told
        .iter()
        .map(|m| (m.place.map(|p| (p.row, p.column)), m.wide, m.high))
        .collect();
    // The wheel fills the first free two places of its deck, the app keeps its
    // phone's place (row 2, column 1), the other deck fills in order.
    assert_eq!(
        placed,
        [
            (Some((0, 0)), 2, 1),
            (Some((2, 1)), 1, 1),
            (Some((0, 0)), 1, 1)
        ]
    );
    assert!(told.iter().all(|m| m.phone_place.is_none()));
    assert!(told.iter().all(|m| m.tablet_place == m.place));
}
