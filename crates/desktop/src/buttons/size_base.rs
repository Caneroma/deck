//! The arrangement a press on a size starts from. While the same button stays
//! chosen on the same deck, every press starts from the deck as it was before the
//! first press, so going back to the first size gives exactly that deck again.
//! The base is forgotten when another button or deck is chosen, when the deck was
//! changed by anything else (a drop, keys, a new or deleted button, a change from
//! outside), and when the section is left (`ButtonsView::leave`). Pure.

use deck_host::macros::places::Place;
use deck_host::macros::tiles::{self, Size};

/// The size and place of each button of a deck, in the deck's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub sizes: Vec<Size>,
    pub places: Vec<Place>,
}

/// What a press starts from: the deck before the first press on `id` in `page`,
/// and what the last press wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Base {
    pub page: String,
    pub id: String,
    pub before: Layout,
    pub written: Layout,
}

/// The base for a press on the button `id` of `page`, whose deck stands as `now`:
/// the kept base when it is the same button on the same deck and the deck is still
/// what it last wrote; else a new base from `now`.
pub fn for_press(kept: Option<&Base>, page: &str, id: &str, now: &Layout) -> Base {
    match kept {
        Some(base) if base.page == page && base.id == id && base.written == *now => base.clone(),
        _ => Base {
            page: page.to_string(),
            id: id.to_string(),
            before: now.clone(),
            written: now.clone(),
        },
    }
}

/// The deck after a press on `size` for the button at `index`: from the base, the
/// button takes the size and only what is in its way moves.
pub fn pressed(base: &Base, index: usize, size: Size) -> Layout {
    let mut sizes = base.before.sizes.clone();
    let places = tiles::resized(&sizes, &base.before.places, index, size);
    sizes[index] = size;
    Layout { sizes, places }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(row: u32, column: u32) -> Place {
        Place::new(row, column)
    }

    /// Three one-tile buttons in a row: aa, bb, xx.
    fn row() -> Layout {
        Layout {
            sizes: vec![Size::new(1, 1); 3],
            places: vec![at(0, 0), at(0, 1), at(0, 2)],
        }
    }

    /// The base after one press on `size` for aa: what was written.
    fn after_press(kept: Option<&Base>, now: &Layout, size: Size) -> Base {
        let base = for_press(kept, "One", "aa", now);
        let written = pressed(&base, 0, size);
        Base { written, ..base }
    }

    #[test]
    fn going_back_to_the_first_size_gives_exactly_the_deck_from_before() {
        let start = row();
        let first = after_press(None, &start, Size::new(2, 2));
        assert_eq!(
            first.written.places,
            [at(0, 0), at(0, 3), at(0, 2)],
            "bb is pushed out"
        );
        let back = after_press(Some(&first), &first.written, Size::new(1, 1));
        assert_eq!(
            back.written, start,
            "the same deck as before the first press"
        );
    }

    #[test]
    fn a_press_on_the_same_button_on_the_same_deck_starts_from_the_base() {
        let start = row();
        let first = after_press(None, &start, Size::new(2, 2));
        let kept = for_press(Some(&first), "One", "aa", &first.written);
        assert_eq!(kept.before, start);
    }

    #[test]
    fn another_button_forgets_the_base() {
        let start = row();
        let first = after_press(None, &start, Size::new(2, 2));
        let other = for_press(Some(&first), "One", "bb", &first.written);
        assert_eq!(
            other.before, first.written,
            "the deck as it is now is the new base"
        );
    }

    #[test]
    fn another_deck_forgets_the_base() {
        let start = row();
        let first = after_press(None, &start, Size::new(2, 2));
        let other = for_press(Some(&first), "Two", "aa", &first.written);
        assert_eq!(other.before, first.written);
    }

    #[test]
    fn a_drop_or_any_other_change_of_the_deck_forgets_the_base() {
        let start = row();
        let first = after_press(None, &start, Size::new(2, 2));
        let moved = Layout {
            places: vec![at(0, 0), at(2, 2), at(0, 2)],
            ..first.written.clone()
        };
        let next = for_press(Some(&first), "One", "aa", &moved);
        assert_eq!(next.before, moved);
    }

    #[test]
    fn a_new_or_deleted_button_forgets_the_base() {
        let start = row();
        let first = after_press(None, &start, Size::new(2, 2));
        let more = Layout {
            sizes: vec![
                Size::new(2, 2),
                Size::new(1, 1),
                Size::new(1, 1),
                Size::new(1, 1),
            ],
            places: vec![at(0, 0), at(0, 3), at(0, 2), at(1, 0)],
        };
        assert_eq!(for_press(Some(&first), "One", "aa", &more).before, more);
        let fewer = Layout {
            sizes: vec![Size::new(2, 2), Size::new(1, 1)],
            places: vec![at(0, 0), at(0, 3)],
        };
        assert_eq!(for_press(Some(&first), "One", "aa", &fewer).before, fewer);
    }

    #[test]
    fn a_bigger_size_moves_only_what_is_in_its_way() {
        let start = row();
        let moved = pressed(&for_press(None, "One", "aa", &start), 0, Size::new(2, 1));
        assert_eq!(moved.places, [at(0, 0), at(0, 3), at(0, 2)]);
        assert_eq!(
            moved.sizes,
            [Size::new(2, 1), Size::new(1, 1), Size::new(1, 1)]
        );
    }
}
