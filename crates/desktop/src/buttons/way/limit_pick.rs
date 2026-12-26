//! "Which one?": the second page of "Control this PC" for the AI limits tile. One
//! card for each provider whose limits can be shown (Claude, OpenCode Go and
//! Antigravity), in the order of `results::PROVIDERS`. A press makes the button of
//! the card at once, as the sentence of a button says it will show it.

use eframe::egui::{Id, Rect, Ui, pos2};

use super::change::{self, Change};
use super::parts::{self, Card, Label, row, scrolled};
use super::results::{self, PROVIDERS};
use super::sheet::Step;
use crate::buttons::choices::Choice;

pub const TITLE: &str = "Which one?";
const CARD_HEIGHT: f32 = 104.0;
const COMPACT_HEIGHT: f32 = 84.0;
const CARD_GAP: f32 = 14.0;
const TITLE_GAP: f32 = 16.0;

/// The line under a provider's card: whose limits the tile shows.
fn line_of(name: &str) -> String {
    format!("Your {name} limits")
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
        for (id, name, picture, colour) in PROVIDERS {
            let cells = row(ui, 1, height, CARD_GAP);
            let line = line_of(name);
            let words = Label {
                title: name,
                line: Some(&line),
                key: change
                    .filter(|change| change::limits_is(id, change))
                    .map(|_| "Now"),
            };
            let card_id = Id::NULL.with(("way-limits", id));
            if parts::card(ui, cells[0], card_id, picture, colour, &words, kind) {
                step = Step::Take(Choice::Limits, Box::new(results::limits_form(id)));
            }
            ui.add_space(CARD_GAP);
        }
        step
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The page's providers are the ones the host reads, in the same order.
    #[test]
    fn the_cards_are_the_providers_the_host_reads() {
        let ids: Vec<&str> = PROVIDERS.iter().map(|(id, ..)| *id).collect();
        assert_eq!(ids, deck_host::usage::PROVIDER_IDS);
    }

    #[test]
    fn each_card_says_whose_limits_it_shows() {
        assert_eq!(line_of("Claude"), "Your Claude limits");
        assert_eq!(line_of("OpenCode Go"), "Your OpenCode Go limits");
    }
}
