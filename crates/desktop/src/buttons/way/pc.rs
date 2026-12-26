//! "What should your PC do?": the second page of "Control this PC". Cards in one
//! column: lock, sleep and the screenshot, from the search's table
//! (`results::THINGS`), and last the brightness of the screen when this PC offers
//! it (a slider or a wheel, its own page). Sleep asks first, as its button does
//! when it is chosen. A press makes the button of the card at once.

use eframe::egui::{Id, Rect, Ui, pos2};

use super::change::{self, Change};
use super::level;
use super::parts::{self, Card, Label, row, scrolled};
use super::reach;
use super::results::{self, Thing};
use super::sheet::Step;
use super::what;
use deck_host::macros::level::LevelOf;

pub const TITLE: &str = "What should your PC do?";
/// The cards of the page, from the search's table.
const CARDS: [&str; 5] = [
    "Lock it",
    "Put it to sleep",
    "Take a screenshot",
    results::LIMITS_TITLE,
    results::TIMER_TITLE,
];
const CARD_HEIGHT: f32 = 104.0;
const COMPACT_HEIGHT: f32 = 84.0;
const CARD_GAP: f32 = 14.0;
const TITLE_GAP: f32 = 16.0;

/// The cards, in the order of the page: the brightness only where this PC offers it.
pub(super) fn cards(offers: deck_host::levels::Offers) -> Vec<&'static Thing> {
    let mut titles: Vec<&str> = CARDS.to_vec();
    if level::offered(LevelOf::Light, offers) {
        titles.push(level::tile_title(LevelOf::Light));
    }
    titles
        .iter()
        .filter_map(|title| results::THINGS.iter().find(|thing| thing.title == *title))
        .collect()
}

/// Shows the page in `ask`, above `foot`. `compact` is the narrow window's
/// cards. Returns the step of a press on a card.
pub fn show(ui: &mut Ui, ask: Rect, foot: Rect, compact: bool, change: Option<&Change>) -> Step {
    let title = parts::title(ui, ask, TITLE);
    let body = Rect::from_min_max(
        pos2(ask.left(), ask.top() + title + TITLE_GAP),
        pos2(ask.right(), foot.top() - 8.0 - parts::ROOM),
    );
    let (height, kind) = if compact {
        (COMPACT_HEIGHT, Card::Compact)
    } else {
        (CARD_HEIGHT, Card::Big)
    };
    scrolled(ui, body, |ui| {
        let mut step = Step::Stay;
        for thing in cards(reach::now().levels) {
            let cells = row(ui, 1, height, CARD_GAP);
            let words = Label {
                title: thing.title,
                line: Some(thing.line),
                key: change.and_then(|change| {
                    change::now_of(&results::thing_found(thing), Some(change)).then_some("Now")
                }),
            };
            let id = Id::NULL.with(("way-pc", thing.title));
            if parts::card(ui, cells[0], id, thing.picture, thing.colour, &words, kind) {
                step = what::take(&results::thing_found(thing));
            }
            ui.add_space(CARD_GAP);
        }
        step
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use deck_host::levels::Offers;

    fn titles(offers: Offers) -> Vec<&'static str> {
        cards(offers).iter().map(|thing| thing.title).collect()
    }

    /// The brightness is a card of this page only where this PC offers it.
    #[test]
    fn the_brightness_is_a_card_only_where_this_pc_offers_it() {
        assert_eq!(
            titles(Offers::default()),
            [
                "Lock it",
                "Put it to sleep",
                "Take a screenshot",
                "AI limits",
                "Timer"
            ]
        );
        let light = Offers {
            light: true,
            ..Offers::default()
        };
        assert_eq!(titles(light).last(), Some(&"Brightness of the screen"));
        assert_eq!(titles(light).len(), 6);
    }
}
