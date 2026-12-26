//! Choosing one of a few: the sliding row with a raised marker
//! The marker slides to the chosen name in 0.28 s.
//! When the names do not fit, each takes its own width, the row scrolls
//! sideways with the chosen one in view, and the edges fade into the slot.

use eframe::egui::{
    self, Color32, Event, Id, Key as KeyCode, Mesh, Rect, Response, Sense, Shape, Ui, pos2, vec2,
};

use super::colors::{MARKER, MARKER_SIDE, SOFT, TEXT, TRAY};
use super::fonts;
use super::key::{self, corners};
use super::motion::{self, EASE};

/// The slot is 48px high: 4px inside it, the names, 4px inside it.
pub const SMALL_HEIGHT: f32 = 48.0;
const PAD: f32 = 4.0;
const NAME_SIZE: f32 = 14.0;
/// Each name has at least 4px on both sides of its words.
pub const NAME_BESIDE: f32 = 4.0;
/// In a row that scrolls each name has 14px on both sides.
const NAME_PADDING: f32 = 14.0;
const NAME_MIN: f32 = 72.0;
const NAME_MAX: f32 = 160.0;
/// The fade at each edge that has more names behind it.
const EDGE: f32 = 28.0;
/// How much of the neighbour stays in view beside the chosen name.
const PEEK: f32 = 44.0;
/// The marker's face ends this far above the slot's bottom; its 3px side is under it.
const MARKER_BELOW: f32 = 7.0;
const MARKER_SIDE_HEIGHT: f32 = 3.0;
/// The springs of the row: choosing a name that is out of view brings it in
/// (0.34 s), and the wheel or a drag moves the row (0.6 s).
const FOLLOW_RESPONSE: f32 = 0.34;
const MOVE_RESPONSE: f32 = 0.6;

/// The widths of the names of a row `avail` wide: equal shares, except that a name
/// that needs more, with `beside` points at each side of its words, takes what it
/// needs and the others share the rest. None when the needs alone do not fit.
pub fn shares(words: &[f32], avail: f32, beside: f32) -> Option<Vec<f32>> {
    let needs: Vec<f32> = words.iter().map(|w| w + 2.0 * beside).collect();
    if needs.iter().sum::<f32>() > avail {
        return None;
    }
    let mut wide = vec![false; needs.len()];
    loop {
        let taken: f32 = needs
            .iter()
            .zip(&wide)
            .filter(|(_, w)| **w)
            .map(|(n, _)| n)
            .sum();
        let others = wide.iter().filter(|w| !**w).count();
        let share = (avail - taken) / others.max(1) as f32;
        let mut settled = true;
        for (need, wide) in needs.iter().zip(&mut wide) {
            if !*wide && *need > share {
                *wide = true;
                settled = false;
            }
        }
        if settled {
            return Some(
                needs
                    .iter()
                    .zip(&wide)
                    .map(|(need, wide)| if *wide { *need } else { share })
                    .collect(),
            );
        }
    }
}

/// The width a name takes when the names do not all fit.
pub fn name_width(words: f32) -> f32 {
    (words + 2.0 * NAME_PADDING).clamp(NAME_MIN, NAME_MAX)
}

/// The index the arrow, Home or End key moves the choice to. None for other keys.
pub fn stepped(current: usize, key: KeyCode, count: usize) -> Option<usize> {
    let last = count.saturating_sub(1);
    match key {
        KeyCode::ArrowRight | KeyCode::ArrowDown => Some((current + 1).min(last)),
        KeyCode::ArrowLeft | KeyCode::ArrowUp => Some(current.saturating_sub(1)),
        KeyCode::Home => Some(0),
        KeyCode::End => Some(last),
        _ => None,
    }
}

/// The scroll that keeps the name from `x` to `x + w` in view, with `peek` of
/// its neighbour visible on each side, and the row inside its content.
pub fn scrolled_to_show(
    offset: f32,
    x: f32,
    w: f32,
    viewport: f32,
    peek: f32,
    content: f32,
) -> f32 {
    let least = x + w + peek - viewport;
    let most = x - peek;
    // Like the mock's clamp: when the name and both neighbours do not fit, its start wins.
    let wanted = offset.max(least).min(most);
    wanted.clamp(0.0, (content - viewport).max(0.0))
}

/// The scroll of a row after the wheel or a drag asked to move it by `delta`
/// (positive: towards the later names), kept inside the names.
pub fn dragged_by(target: f32, delta: f32, content: f32, viewport: f32) -> f32 {
    (target + delta).clamp(0.0, (content - viewport).max(0.0))
}

/// Where the row's scroll is heading, which choice it last brought into view,
/// and the spring it moves with. Kept between frames.
#[derive(Clone, Copy, Debug)]
struct RowScroll {
    target: f32,
    chosen: Option<usize>,
    response: f32,
}

/// One sliding row: the names and which one is chosen.
pub struct Seg<'a> {
    pub id: Id,
    pub items: &'a [&'a str],
    pub chosen: usize,
    pub enabled: bool,
    pub width: f32,
    /// The room at each side of a name's words, at least.
    pub beside: f32,
}

/// Shows the row and returns the name that was chosen this frame, if another was.
pub fn seg_small(ui: &mut Ui, s: &Seg) -> Option<usize> {
    let (slot, _) = ui.allocate_exact_size(vec2(s.width, SMALL_HEIGHT), Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(slot, corners(14.0), TRAY);
    let inner = slot.shrink(PAD);
    let last = s.items.len().checked_sub(1)?;
    let chosen = s.chosen.min(last);
    let font = fonts::medium(NAME_SIZE);
    let face = SMALL_HEIGHT - PAD - MARKER_BELOW;
    let words: Vec<f32> = s
        .items
        .iter()
        .map(|item| {
            painter
                .layout_no_wrap((*item).to_owned(), font.clone(), TEXT)
                .size()
                .x
        })
        .collect();
    let even = shares(&words, inner.width(), s.beside);
    let crowded = even.is_none();
    let widths = even.unwrap_or_else(|| words.iter().map(|w| name_width(*w)).collect());
    let mut lefts = Vec::with_capacity(widths.len());
    let mut at = 0.0;
    for w in &widths {
        lefts.push(at);
        at += w;
    }
    let content = at;

    // The row itself takes the focus and the drag; the names are registered after it, so they get the clicks.
    let slot_response = ui.interact(slot, s.id, Sense::click_and_drag());
    key::keep_arrows(ui, &slot_response);

    // The row scrolls only when names are crowded. The wheel and a drag move it, and
    // choosing a name that is out of view brings it into view; a spring carries it there.
    let scroll_id = s.id.with("scroll");
    let row_id = s.id.with("row-scroll");
    let offset = if crowded {
        let (x, w) = (lefts[chosen], widths[chosen]);
        let drag = if slot_response.dragged() {
            -slot_response.drag_delta().x
        } else {
            0.0
        };
        let wheel = if ui.rect_contains_pointer(slot) {
            let scrolled = ui.input(|i| i.smooth_scroll_delta);
            -(scrolled.x + scrolled.y)
        } else {
            0.0
        };
        let mut row = ui
            .ctx()
            .data(|d| d.get_temp::<RowScroll>(row_id))
            .unwrap_or(RowScroll {
                target: 0.0,
                chosen: None,
                response: FOLLOW_RESPONSE,
            });
        if drag + wheel != 0.0 {
            row.target = dragged_by(row.target, drag + wheel, content, inner.width());
            row.response = MOVE_RESPONSE;
        }
        if row.chosen != Some(chosen) {
            row.target = scrolled_to_show(row.target, x, w, inner.width(), PEEK, content);
            row.chosen = Some(chosen);
            row.response = FOLLOW_RESPONSE;
        }
        ui.ctx().data_mut(|d| d.insert_temp(row_id, row));
        motion::spring(ui, scroll_id, row.target, 1.0, row.response)
    } else {
        0.0
    };

    // The marker slides to the chosen name.
    let marker_x = motion::tween(ui, s.id.with("marker-x"), lefts[chosen], |_| (0.28, EASE));
    let marker_w = motion::tween(ui, s.id.with("marker-w"), widths[chosen], |_| (0.28, EASE));
    let clipped = ui.painter_at(slot);
    let marker = Rect::from_min_size(
        pos2(inner.left() + marker_x - offset, inner.top()),
        vec2(marker_w, face),
    );
    let side = Rect::from_min_max(
        pos2(marker.left(), marker.top() + MARKER_SIDE_HEIGHT),
        pos2(marker.right(), marker.bottom() + MARKER_SIDE_HEIGHT),
    );
    clipped.rect_filled(side, corners(11.0), MARKER_SIDE);
    key::paint_face(&clipped, marker, 11.0, MARKER, Some(14.0));

    let mut picked = None;
    let mut focused = slot_response.has_focus();
    for (index, item) in s.items.iter().enumerate() {
        let rect = Rect::from_min_size(
            pos2(inner.left() + lefts[index] - offset, inner.top()),
            vec2(widths[index], inner.height()),
        );
        let colour = if index == chosen { TEXT } else { SOFT };
        // The words stand in the middle of the marker, lifted by what egui sets
        // 14px words lower than a browser does.
        let middle = pos2(rect.center().x, rect.top() + face / 2.0 - 2.0);
        clipped.text(
            middle,
            egui::Align2::CENTER_CENTER,
            *item,
            font.clone(),
            colour,
        );
        let sense = if s.enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        };
        let response: Response = ui.interact(rect.intersect(inner), s.id.with(index), sense);
        key::keep_arrows(ui, &response);
        let response = if s.enabled {
            response.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            response
        };
        focused |= response.has_focus();
        let name = (*item).to_owned();
        let selected = index == chosen;
        let enabled = s.enabled;
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, enabled, selected, name.clone())
        });
        if s.enabled && response.clicked() && index != chosen {
            picked = Some(index);
        }
    }

    // Edges that have more names behind them fade into the slot.
    if crowded {
        if offset > 0.5 {
            fade(
                &clipped,
                Rect::from_min_size(inner.min, vec2(EDGE, inner.height())),
                true,
            );
        }
        if offset < content - inner.width() - 0.5 {
            let right = Rect::from_min_size(
                pos2(inner.right() - EDGE, inner.top()),
                vec2(EDGE, inner.height()),
            );
            fade(&clipped, right, false);
        }
    }

    if s.enabled && focused {
        let typed = ui.input(|i| {
            i.events.iter().find_map(|e| match e {
                Event::Key {
                    key, pressed: true, ..
                } => Some(*key),
                _ => None,
            })
        });
        if let Some(next) = typed.and_then(|key| stepped(chosen, key, s.items.len()))
            && next != chosen
        {
            picked = Some(next);
        }
        if key::keyboard_in_use(ui) {
            key::outline(&painter, slot, 14.0);
        }
    }
    picked
}

/// A strip from the slot's colour at the edge to nothing, over `rect`.
fn fade(painter: &egui::Painter, rect: Rect, at_left: bool) {
    let solid = TRAY;
    let clear = Color32::from_rgba_unmultiplied(solid.r(), solid.g(), solid.b(), 0);
    let (near, far) = if at_left {
        (rect.left(), rect.right())
    } else {
        (rect.right(), rect.left())
    };
    let mut mesh = Mesh::default();
    let (top, bottom) = (rect.top(), rect.bottom());
    mesh.colored_vertex(pos2(near, top), solid);
    mesh.colored_vertex(pos2(near, bottom), solid);
    mesh.colored_vertex(pos2(far, top), clear);
    mesh.colored_vertex(pos2(far, bottom), clear);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    painter.add(Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;

    use eframe::egui::{
        Event as E, FontDefinitions, Modifiers, PointerButton, RawInput, pos2 as p2,
    };

    #[test]
    fn the_small_row_gives_a_long_name_its_room_and_shares_the_rest() {
        // "30 seconds" needs more than a quarter of the row; the other three share what is left.
        let widths = shares(&[78.0, 58.0, 62.0, 40.0], 316.0, 4.0).expect("they fit");
        assert_eq!(widths, vec![86.0, 230.0 / 3.0, 230.0 / 3.0, 230.0 / 3.0]);
        assert_eq!(shares(&[40.0, 40.0], 316.0, 4.0), Some(vec![158.0, 158.0]));
        assert_eq!(shares(&[78.0, 58.0, 62.0, 40.0, 78.0], 316.0, 4.0), None);
    }

    #[test]
    fn names_are_between_72_and_160_wide_with_fourteen_pixels_each_side() {
        assert_eq!(name_width(10.0), 72.0);
        assert_eq!(name_width(60.0), 88.0);
        assert_eq!(name_width(400.0), 160.0);
    }

    #[test]
    fn arrows_move_the_choice_and_stop_at_the_ends() {
        assert_eq!(stepped(1, KeyCode::ArrowRight, 3), Some(2));
        assert_eq!(stepped(2, KeyCode::ArrowRight, 3), Some(2));
        assert_eq!(stepped(1, KeyCode::ArrowLeft, 3), Some(0));
        assert_eq!(stepped(0, KeyCode::ArrowLeft, 3), Some(0));
        assert_eq!(stepped(1, KeyCode::Home, 3), Some(0));
        assert_eq!(stepped(1, KeyCode::End, 3), Some(2));
        assert_eq!(stepped(1, KeyCode::Tab, 3), None);
    }

    #[test]
    fn the_wheel_and_a_drag_move_the_row_and_stop_at_its_ends() {
        // The wheel or the finger moves the row by the amount asked, in both directions.
        assert_eq!(dragged_by(0.0, 40.0, 600.0, 300.0), 40.0);
        assert_eq!(dragged_by(40.0, -25.0, 600.0, 300.0), 15.0);
        // Past either end it stops at the end.
        assert_eq!(dragged_by(10.0, -50.0, 600.0, 300.0), 0.0);
        assert_eq!(dragged_by(290.0, 50.0, 600.0, 300.0), 300.0);
    }

    #[test]
    fn the_chosen_name_is_kept_in_view_with_a_piece_of_its_neighbour() {
        // A name 100 to 200 in a 150 px view that cannot show both neighbours: its
        // start shows, with 44 px of the neighbour before it.
        assert_eq!(
            scrolled_to_show(0.0, 100.0, 100.0, 150.0, 44.0, 600.0),
            56.0
        );
        // In a wider view the name is in view with its neighbours: nothing moves.
        assert_eq!(
            scrolled_to_show(50.0, 100.0, 100.0, 300.0, 44.0, 600.0),
            50.0
        );
        // Partly hidden on the left: the view moves back to show the neighbour.
        assert_eq!(
            scrolled_to_show(60.0, 100.0, 100.0, 300.0, 44.0, 600.0),
            56.0
        );
        // Never past the start or the end of the row.
        assert_eq!(scrolled_to_show(500.0, 0.0, 100.0, 150.0, 44.0, 600.0), 0.0);
        assert_eq!(
            scrolled_to_show(0.0, 590.0, 10.0, 150.0, 44.0, 600.0),
            450.0
        );
    }

    /// One frame of a row at `chosen`, with `events`; returns what it picked.
    struct Row {
        ctx: egui::Context,
        time: f64,
        placed: bool,
    }

    impl Row {
        fn new() -> Self {
            let ctx = egui::Context::default();
            let mut fonts = FontDefinitions::default();
            super::super::fonts::add_to(&mut fonts);
            ctx.set_fonts(fonts);
            Self {
                ctx,
                time: 0.0,
                placed: false,
            }
        }

        /// One frame of the row. The first call is spent on placing its area.
        fn frame(&mut self, events: Vec<E>, chosen: usize, items: &[&str]) -> Option<usize> {
            if !self.placed {
                self.placed = true;
                self.draw(vec![], chosen, items);
            }
            self.draw(events, chosen, items)
        }

        fn draw(&mut self, events: Vec<E>, chosen: usize, items: &[&str]) -> Option<usize> {
            self.time += 1.0 / 60.0;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(p2(0.0, 0.0), vec2(600.0, 200.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let id = Id::unique("row");
            let mut result = None;
            let mut output = self.ctx.run_ui(input, |ui| {
                egui::Area::new(Id::unique("row-area"))
                    .fixed_pos(p2(20.0, 20.0))
                    .show(ui.ctx(), |ui| {
                        result = seg_small(
                            ui,
                            &Seg {
                                id,
                                items,
                                chosen,
                                enabled: true,
                                width: 400.0,
                                beside: NAME_BESIDE,
                            },
                        );
                    });
            });
            output.textures_delta.clear();
            result
        }
    }

    fn key_event(key: KeyCode) -> E {
        E::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn an_arrow_key_on_the_focused_row_moves_the_choice() {
        let items = ["Everyday", "Stream", "Dev"];
        let mut row = Row::new();
        // Focus goes to a widget that was drawn in an earlier frame, so draw first.
        row.frame(vec![], 0, &items);
        row.ctx.memory_mut(|m| m.request_focus(Id::unique("row")));
        assert_eq!(row.frame(vec![], 0, &items), None);
        assert_eq!(
            row.frame(vec![key_event(KeyCode::ArrowRight)], 0, &items),
            Some(1)
        );
        assert_eq!(row.frame(vec![key_event(KeyCode::End)], 0, &items), Some(2));
    }

    #[test]
    fn arrows_do_nothing_without_the_focus() {
        let items = ["Everyday", "Stream", "Dev"];
        let mut row = Row::new();
        row.frame(vec![], 0, &items);
        assert_eq!(
            row.frame(vec![key_event(KeyCode::ArrowRight)], 0, &items),
            None
        );
    }

    #[test]
    fn a_tap_on_another_name_chooses_it() {
        let items = ["Everyday", "Stream", "Dev"];
        let mut row = Row::new();
        // Lay the row out once so that the names have their places.
        row.frame(vec![], 0, &items);
        // The row is 400 wide at (20, 20): the third name is around x = 20 + 4 + 2 * 129 + 60.
        let at = p2(20.0 + 4.0 + 2.0 * 129.0 + 60.0, 20.0 + 26.0);
        let press = |pressed| E::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        row.frame(vec![E::PointerMoved(at)], 0, &items);
        row.frame(vec![press(true)], 0, &items);
        let picked = row.frame(vec![press(false)], 0, &items);
        assert_eq!(picked, Some(2));
    }

    #[test]
    fn a_row_with_no_names_draws_and_picks_nothing() {
        let mut row = Row::new();
        assert_eq!(row.frame(vec![], 0, &[]), None);
        assert_eq!(
            row.frame(vec![key_event(KeyCode::ArrowRight)], 0, &[]),
            None
        );
    }

    #[test]
    fn a_choice_past_the_end_marks_the_last_name() {
        let mut row = Row::new();
        assert_eq!(row.frame(vec![], 5, &["Everyday", "Stream"]), None);
    }

    /// The provider row keeps ten points at each side of a name that needs more room.
    #[test]
    fn a_name_that_needs_more_keeps_ten_points_at_each_side() {
        let widths = shares(&[30.0, 100.0, 60.0], 280.0, 10.0).expect("they fit");
        assert!(widths[1] >= 100.0 + 20.0, "{widths:?}");
        assert!(widths.iter().sum::<f32>() <= 280.0 + 0.01);
    }
}
