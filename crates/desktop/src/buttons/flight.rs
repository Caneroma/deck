//! The flight of a button that "Add to my deck" has made: from its place on the
//! sheet, a little beyond its place in the deck and back, and a short press when
//! it lands. The sheet fades meanwhile.
//! Nobody waits for it: the deck works during the flight, and a press counts.
//! Reduced motion has no flight. The geometry is pure; `ButtonsView` draws it.

use eframe::egui::{self, Context, Id, Order, Rect, UiBuilder, pos2};

use super::deck;
use super::model::Item;
use super::way::Way;
use super::{ButtonsView, Snapshot};
use crate::look::key::{self, DeckOptions};
use crate::look::motion::{self, Curve};

/// The flight, in seconds: 460 ms.
pub const FLIGHT_SECS: f64 = 0.46;
/// The sheet fades in 160 ms, well before the button lands: two pages through
/// each other are hard to look at.
pub const FADE_SECS: f64 = 0.16;
/// The press when it lands: 110 ms down.
pub const LAND_SECS: f64 = 0.11;
/// The curve of the flight: it goes a little beyond its place and comes back.
pub const CURVE: Curve = Curve([0.3, 1.25, 0.45, 1.0]);

/// Where the sheet's button was last drawn, written by the hero of the sheet.
pub fn hero_id() -> Id {
    Id::NULL.with("way-hero-place")
}

/// The sheet of a button that was added, fading while its button flies.
pub struct Leaving {
    pub way: Way,
    pub since: f64,
}

/// Whether a flight starts: not with reduced motion, and only from a place that
/// was on the sheet.
pub fn starts(reduced: bool, from: Option<Rect>) -> bool {
    !reduced && from.is_some()
}

/// The place of the flying button `progress` of the way to `to`: `progress` 0 is
/// `from`, 1 is `to`, and in between it may go beyond `to` (the curve overshoots).
pub fn place(from: Rect, to: Rect, progress: f32) -> Rect {
    let lerp = |a: eframe::egui::Pos2, b: eframe::egui::Pos2| {
        pos2(a.x + (b.x - a.x) * progress, a.y + (b.y - a.y) * progress)
    };
    Rect::from_min_max(lerp(from.min, to.min), lerp(from.max, to.max))
}

/// How far the flight is after `elapsed` seconds, from 0 to 1 along the time.
pub fn time_fraction(elapsed: f64) -> f32 {
    (elapsed / FLIGHT_SECS).clamp(0.0, 1.0) as f32
}

/// The opacity of the sheet while it fades: 1 at the start, 0 after `FADE_SECS`.
pub fn fade(elapsed: f64) -> f32 {
    (1.0 - (elapsed / FADE_SECS).clamp(0.0, 1.0)) as f32
}

/// A button in flight: the stored button, where it starts, when it started, and
/// where its place in the deck is, once that place has been drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Flight {
    pub item: Item,
    pub from: Rect,
    pub started: f64,
    pub to: Option<Rect>,
}

impl Flight {
    /// Where the button is drawn at `now`. Until its place is known it stays where it starts.
    pub fn rect_at(&self, now: f64) -> Rect {
        match self.to {
            Some(to) => place(self.from, to, CURVE.at(time_fraction(now - self.started))),
            None => self.from,
        }
    }

    /// Whether the button is still on its way (its own place is not drawn yet).
    pub fn flying(&self, now: f64) -> bool {
        now - self.started < FLIGHT_SECS
    }

    /// Whether the button is pressed down as it lands.
    pub fn landing(&self, now: f64) -> bool {
        let elapsed = now - self.started;
        (FLIGHT_SECS..FLIGHT_SECS + LAND_SECS).contains(&elapsed)
    }

    /// Whether the flight and its press are over.
    pub fn over(&self, now: f64) -> bool {
        now - self.started >= FLIGHT_SECS + LAND_SECS
    }
}

impl ButtonsView {
    /// The button that "Add to my deck" made flies from the sheet to its place in
    /// the deck, and the sheet fades meanwhile. Without motion the sheet just closes.
    pub(crate) fn start_flight(&mut self, ctx: &Context, mut way: Way) {
        let now = ctx.input(|input| input.time);
        let from = ctx.data(|data| data.get_temp::<Rect>(hero_id()));
        let chosen = self.chosen.clone();
        if let (true, Some(item), Some(from)) = (starts(motion::reduced(), from), chosen, from) {
            self.flight = Some(Flight {
                item,
                from,
                started: now,
                to: None,
            });
            way.flying = true;
            self.leaving = Some(Leaving { way, since: now });
        }
        ctx.request_repaint();
    }

    /// For a key of the open deck at `rect`: whether it is in flight and not yet
    /// drawn in its place (hidden), and whether it is landing (pressed). Where the
    /// place is, is recorded for the flight.
    pub(crate) fn flight_state(&mut self, item: &Item, rect: Rect, now: f64) -> (bool, bool) {
        match self.flight.as_mut().filter(|f| f.item == *item) {
            Some(flight) => {
                flight.to = Some(rect);
                (flight.flying(now), flight.landing(now))
            }
            None => (false, false),
        }
    }

    /// A button in flight that is not on the open deck does not fly on.
    pub(crate) fn keep_flight_on(&mut self, items: &[Item]) {
        if self
            .flight
            .as_ref()
            .is_some_and(|flight| !items.contains(&flight.item))
        {
            self.flight = None;
        }
    }

    /// Draws the sheet that fades and the button that flies, over everything;
    /// forgets both when they are over. Runs before the sheet is drawn.
    pub(crate) fn show_flight(&mut self, ctx: &Context, snap: &Snapshot, area: Rect) {
        let now = ctx.input(|input| input.time);
        if let Some(leaving) = self.leaving.as_mut() {
            if now - leaving.since >= FADE_SECS {
                self.leaving = None;
            } else {
                let page = super::way_flow::sheet_area(area);
                let alpha = fade(now - leaving.since);
                super::way::sheet::fade(ctx, &mut leaving.way, &mut self.programs, page, alpha);
                ctx.request_repaint();
            }
        }
        if self.flight.as_ref().is_some_and(|flight| flight.over(now)) {
            self.flight = None;
        }
        let Some(flight) = self.flight.clone() else {
            return;
        };
        if flight.flying(now) {
            self.draw_flying(ctx, snap, &flight, now);
            ctx.request_repaint();
        }
    }

    /// The button on its way: drawn over the sheet, where the pointer goes through it.
    fn draw_flying(&self, ctx: &Context, snap: &Snapshot, flight: &Flight, now: f64) {
        let rect = flight.rect_at(now);
        // A wheel or a slider flies with its own face, as it stands on the deck.
        if let Some((def, kind)) = super::deck_controls::control_of(&flight.item, snap) {
            egui::Area::new(Id::NULL.with("way-flight"))
                .order(Order::Tooltip)
                .fixed_pos(rect.min)
                .interactable(false)
                .show(ctx, |ui| {
                    ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                        self.paint_control_lifted(ui, rect, def, kind);
                    });
                });
            return;
        }
        let look = deck::look_for(self, snap, &flight.item);
        // Its own id: the place it leaves in the deck has the same button under the same id.
        let key = deck::deck_key_of(Id::NULL.with("way-flight-key"), &look, rect.width());
        egui::Area::new(Id::NULL.with("way-flight"))
            .order(Order::Tooltip)
            .fixed_pos(rect.min)
            .interactable(false)
            .show(ctx, |ui| {
                ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                    let options = DeckOptions {
                        height: Some(rect.height()),
                        ..DeckOptions::default()
                    };
                    key::deck_key_with(ui, &key, options);
                });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(pos2(x, y), eframe::egui::vec2(w, h))
    }

    #[test]
    fn the_flight_starts_from_the_sheet_and_not_with_reduced_motion() {
        let from = at(0.0, 0.0, 178.0, 112.0);
        assert!(starts(false, Some(from)));
        assert!(!starts(true, Some(from)), "reduced motion has no flight");
        assert!(
            !starts(false, None),
            "a button not on the sheet does not fly"
        );
    }

    #[test]
    fn the_flight_is_at_its_start_at_nothing_and_at_its_place_at_the_end() {
        let from = at(10.0, 20.0, 178.0, 112.0);
        let to = at(600.0, 300.0, 158.0, 96.0);
        assert_eq!(place(from, to, 0.0), from);
        assert_eq!(place(from, to, 1.0), to);
    }

    #[test]
    fn the_flight_goes_a_little_beyond_its_place_and_comes_back() {
        let from = at(0.0, 0.0, 178.0, 112.0);
        let to = at(400.0, 400.0, 158.0, 96.0);
        let mut beyond = false;
        let mut last = 0.0f32;
        for step in 1..=100 {
            let now = FLIGHT_SECS * f64::from(step) / 100.0;
            let rect = Flight {
                item: Item::Stored("b".into()),
                from,
                started: 0.0,
                to: Some(to),
            }
            .rect_at(now);
            if rect.min.y > to.min.y {
                beyond = true;
            }
            last = rect.min.y;
        }
        assert!(beyond, "the button goes past its place at some time");
        assert_eq!(last, to.min.y, "and is at its place at the end");
    }

    #[test]
    fn the_flight_takes_460_milliseconds_and_the_press_on_landing_110_more() {
        assert_eq!(FLIGHT_SECS, 0.46);
        assert_eq!(LAND_SECS, 0.11);
        let flight = Flight {
            item: Item::Stored("b".into()),
            from: at(0.0, 0.0, 10.0, 10.0),
            started: 1.0,
            to: None,
        };
        // The press starts when the flight lands, 0.46 s after the start at 1.0.
        assert!(flight.flying(1.2));
        assert!(!flight.flying(1.5));
        assert!(!flight.landing(1.2));
        assert!(flight.landing(1.50));
        assert!(flight.landing(1.56));
        assert!(!flight.landing(1.58));
        assert!(!flight.over(1.56));
        assert!(flight.over(1.58));
    }

    #[test]
    fn the_sheet_fades_from_full_to_nothing_in_160_milliseconds_while_the_button_flies() {
        assert_eq!(FADE_SECS, 0.16);
        assert_eq!(fade(0.0), 1.0);
        assert!((fade(FADE_SECS / 2.0) - 0.5).abs() < 1e-6);
        assert_eq!(fade(FADE_SECS), 0.0);
        assert_eq!(fade(10.0), 0.0);
    }

    #[test]
    fn until_its_place_is_drawn_the_button_stays_where_it_starts() {
        let from = at(5.0, 6.0, 178.0, 112.0);
        let flight = Flight {
            item: Item::Stored("b".into()),
            from,
            started: 0.0,
            to: None,
        };
        assert_eq!(flight.rect_at(0.3), from);
    }
}
