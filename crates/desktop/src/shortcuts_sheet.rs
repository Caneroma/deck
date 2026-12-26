//! The Shortcuts sheet of the PC window: a large sheet in the middle over the dimmed
//! window, with the sliding row "On this PC | On your phone and tablet". "On this
//! PC" is the keys of `shortcuts.rs`, two columns of groups; the other half is the
//! gestures of the devices, with a small drawing for each. Nothing in it can be
//! changed. It opens from the side menu's row, ? or F1; Esc, the X, a click beside
//! it, ? and F1 close it, and the keyboard is on the X when it opens.

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Frame, Id, Key, Layout, Margin, Modal, Modifiers,
    Pos2, Rect, ScrollArea, Sense, Stroke, Ui, pos2, vec2,
};

use crate::look::colors::{MARKER, SOFT, TEXT, TRAY};
use crate::look::fonts;
use crate::look::key::{self, corners};
use crate::shortcuts::{self, Cap, Drawing, GestureGroup, Group, Part};

/// The sheet is 860 wide and at most 640 high; it keeps 16 points from the window's edges.
const WIDTH: f32 = 860.0;
const MAX_HEIGHT: f32 = 640.0;
const EDGE: f32 = 16.0;
/// The sheet's own corners: 26 points, as every sheet has.
const RADIUS: u8 = 26;
/// Dimming behind the sheet: the ground's dark blue at about two thirds.
const DIM: Color32 = Color32::from_rgba_unmultiplied_const(6, 10, 19, 168);
/// A key cap is 28 points high and sunk into the tray; its top edge is a darker line.
const CAP_HEIGHT: f32 = 28.0;
const CAP_RADIUS: f32 = 9.0;
const CAP_EDGE: Color32 = Color32::from_rgb(0x06, 0x0A, 0x13);
const CAP_SIZE: f32 = 14.0;
const WORDS_SIZE: f32 = 15.0;
const HEAD_SIZE: f32 = 13.0;
const ROW_HEIGHT: f32 = 31.0;
const GESTURE_ROW: f32 = 44.0;
const GESTURE_WELL: f32 = 34.0;
/// The space between the two columns of the sheet.
const COLUMN_GAP: f32 = 28.0;
const TITLE_SIZE: f32 = 22.0;
const SEGMENT_HEIGHT: f32 = 44.0;

const ON_THIS_PC: &str = "On this PC";
const ON_DEVICES: &str = "On your phone and tablet";
const NOT_WHILE_TYPING: &str = "None of these act while you type in a field.";

/// The two halves of the sheet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Half {
    #[default]
    OnThisPc,
    OnDevices,
}

/// Whether the sheet is open, which half it shows, and where the keyboard goes back to.
#[derive(Debug, Default)]
pub struct Sheet {
    open: bool,
    half: Half,
    /// What had the keyboard when the sheet opened; given back on the frame after closing.
    focus_from: Option<Id>,
    give_back: Option<Id>,
}

impl Sheet {
    /// Opens the sheet on "On this PC", with the keyboard on its X.
    pub fn open(&mut self, ctx: &egui::Context) {
        if self.open {
            return;
        }
        self.open = true;
        self.half = Half::OnThisPc;
        self.focus_from = ctx.memory(|memory| memory.focused());
        ctx.memory_mut(|memory| memory.request_focus(close_id()));
    }

    fn close(&mut self) {
        self.open = false;
        self.give_back = self.focus_from.take();
    }
}

fn close_id() -> Id {
    Id::NULL.with("drawerdeck-shortcuts-close")
}

fn half_id(half: Half) -> Id {
    Id::NULL.with(("drawerdeck-shortcuts-half", half as u8))
}

/// Takes the keys of the sheet on the frame, before the window does: Esc, ? and F1
/// close it when it is open; when it is shut, ? and F1 open it unless `blocked`
/// (somebody types in a field, records keys, or another sheet or question is open).
/// The keyboard goes back to where it was on the frame after closing.
pub fn take_keys(ctx: &egui::Context, sheet: &mut Sheet, blocked: bool) {
    // Read before the keys are taken, so that the keyboard mode sees them.
    key::note_input(ctx);
    if sheet.open {
        let escape = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
        if escape || shortcuts::take_opener(ctx, false) {
            sheet.close();
        }
        return;
    }
    if let Some(id) = sheet.give_back.take() {
        ctx.memory_mut(|memory| memory.request_focus(id));
    }
    if shortcuts::take_opener(ctx, blocked) {
        sheet.open(ctx);
    }
}

/// Draws the sheet while it is open, over the dimmed window.
pub fn show(ctx: &egui::Context, sheet: &mut Sheet) {
    if !sheet.open {
        return;
    }
    let screen = ctx.content_rect();
    let width = WIDTH.min(screen.width() - 2.0 * EDGE);
    let max_height = MAX_HEIGHT.min(screen.height() - 2.0 * EDGE);
    let modal = Modal::new(Id::NULL.with("drawerdeck-shortcuts"))
        .frame(Frame::NONE)
        .backdrop_color(DIM)
        .show(ctx, |ui| {
            Frame::NONE
                .fill(crate::look::colors::SHEET)
                .corner_radius(CornerRadius::same(RADIUS))
                .inner_margin(Margin {
                    left: 28,
                    right: 28,
                    top: 20,
                    bottom: 16,
                })
                .show(ui, |ui| {
                    ui.set_width(width - 56.0);
                    ui.set_max_height(max_height);
                    let close = header(ui);
                    ui.add_space(10.0);
                    let half = segments(ui, sheet);
                    ui.add_space(10.0);
                    // What the head and the note take, the rest is the rows' room.
                    let body =
                        (max_height - 40.0 - 46.0 - 10.0 - SEGMENT_HEIGHT - 10.0 - 40.0).max(120.0);
                    ScrollArea::vertical()
                        .max_height(body)
                        .auto_shrink([false, true])
                        .show(ui, |ui| match half {
                            Half::OnThisPc => on_this_pc(ui),
                            Half::OnDevices => on_devices(ui),
                        });
                    if half == Half::OnThisPc {
                        ui.add_space(6.0);
                        ui.label(egui::RichText::new(NOT_WHILE_TYPING).size(14.0).color(SOFT));
                    }
                    close
                })
                .inner
        });
    if modal.inner || modal.backdrop_response.clicked() {
        sheet.close();
    }
}

/// The title and the X. Returns true when the X was pressed.
fn header(ui: &mut Ui) -> bool {
    let mut pressed = false;
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 46.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.label(
                egui::RichText::new("Shortcuts")
                    .font(fonts::medium(TITLE_SIZE))
                    .color(TEXT),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let id = close_id();
                let (rect, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
                let response = ui.interact(rect, id, Sense::click());
                key::keep_arrows(ui, &response);
                let (acted, _) = key::press(ui, id, true, &response);
                let painter = ui.painter();
                painter.rect_filled(rect, corners(12.0), MARKER);
                key::picture(painter, rect.center(), "x", 20.0, TEXT);
                if response.has_focus() && key::keyboard_in_use(ui) {
                    key::outline(ui.painter(), rect, 12.0);
                }
                response
                    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Close"));
                pressed = acted;
            });
        },
    );
    pressed
}

/// The sliding row of the two halves. A tap or Enter chooses one; the arrows move
/// between them. Returns the half to show.
fn segments(ui: &mut Ui, sheet: &mut Sheet) -> Half {
    let width = ui.available_width();
    let (tray, _) = ui.allocate_exact_size(vec2(width, SEGMENT_HEIGHT), Sense::hover());
    ui.painter().rect_filled(tray, corners(14.0), TRAY);
    let halves = [(Half::OnThisPc, ON_THIS_PC), (Half::OnDevices, ON_DEVICES)];
    let half_width = tray.width() / 2.0;
    for (index, (half, label)) in halves.into_iter().enumerate() {
        let rect = Rect::from_min_size(
            pos2(tray.left() + index as f32 * half_width, tray.top()),
            vec2(half_width, SEGMENT_HEIGHT),
        );
        let id = half_id(half);
        let response = ui.interact(rect, id, Sense::click());
        key::keep_arrows(ui, &response);
        let (acted, _) = key::press(ui, id, true, &response);
        if acted || response.clicked() {
            sheet.half = half;
        }
        let chosen = sheet.half == half;
        let painter = ui.painter();
        if chosen {
            painter.rect_filled(rect.shrink(4.0), corners(11.0), MARKER);
        }
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            fonts::medium(15.0),
            if chosen { TEXT } else { SOFT },
        );
        if response.has_focus() && key::keyboard_in_use(ui) {
            key::outline(ui.painter(), rect.shrink(2.0), 12.0);
        }
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, true, chosen, label.to_owned())
        });
    }
    sheet.half
}

/// The keys "On this PC": two columns of groups.
fn on_this_pc(ui: &mut Ui) {
    columns(ui, |ui, column| {
        let groups: &[Group] = if column == 0 {
            &shortcuts::LEFT
        } else {
            &shortcuts::RIGHT
        };
        for (index, group) in groups.iter().enumerate() {
            group_keys(ui, group, index == 0);
        }
    });
}

/// The gestures of the devices: two columns, each with its groups.
fn on_devices(ui: &mut Ui) {
    columns(ui, |ui, column| {
        let groups: &[GestureGroup] = if column == 0 {
            &shortcuts::GESTURES_LEFT
        } else {
            &shortcuts::GESTURES_RIGHT
        };
        for (index, group) in groups.iter().enumerate() {
            group_gestures(ui, group, index == 0);
        }
    });
}

/// Two columns side by side with the sheet's gap between them; `each` draws column 0 or 1.
fn columns(ui: &mut Ui, mut each: impl FnMut(&mut Ui, usize)) {
    let width = (ui.available_width() - COLUMN_GAP) / 2.0;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = COLUMN_GAP;
        for column in 0..2 {
            ui.vertical(|ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 0.0;
                each(ui, column);
            });
        }
    });
}

fn heading(ui: &mut Ui, name: &str, first: bool) {
    ui.add_space(if first { 0.0 } else { 12.0 });
    ui.label(
        egui::RichText::new(name)
            .font(fonts::medium(14.0))
            .color(SOFT),
    );
    ui.add_space(4.0);
}

fn group_keys(ui: &mut Ui, group: &Group, first: bool) {
    heading(ui, group.name, first);
    for line in group.lines {
        key_row(ui, line.words, line.parts);
    }
}

/// One line: its words at the left, its caps at the right, all at one right edge.
fn key_row(ui: &mut Ui, words: &str, parts: &[Part]) {
    let font = fonts::text(WORDS_SIZE);
    let caps = shortcuts::caps(parts);
    let widths: Vec<f32> = caps.iter().map(|cap| cap_width(ui, cap)).collect();
    let caps_width: f32 = widths.iter().sum::<f32>() + 5.0 * caps.len().saturating_sub(1) as f32;
    let words_width = (ui.available_width() - caps_width - 12.0).max(40.0);
    let galley = ui
        .painter()
        .layout(words.to_owned(), font, TEXT, words_width);
    let height = ROW_HEIGHT.max(galley.size().y + 6.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter().galley(
        pos2(rect.left(), rect.center().y - galley.size().y / 2.0),
        galley,
        TEXT,
    );
    let mut right = rect.right();
    for (cap, width) in caps.iter().zip(&widths).rev() {
        let cell = Rect::from_min_max(pos2(right - width, rect.top()), pos2(right, rect.bottom()));
        paint_cap(ui, cell, cap);
        right -= width + 5.0;
    }
}

/// The width a cap takes: a key cap is at least 28 points wide; a joining word is its text.
fn cap_width(ui: &Ui, cap: &Cap) -> f32 {
    match cap {
        Cap::Word(word) => (text_width(ui, word, CAP_SIZE) + 16.0).max(CAP_HEIGHT),
        Cap::Icon(_) => CAP_HEIGHT,
        Cap::Or => text_width(ui, "or", HEAD_SIZE),
        Cap::Dash => text_width(ui, "–", HEAD_SIZE),
    }
}

fn text_width(ui: &Ui, text: &str, size: f32) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), fonts::text(size), TEXT)
        .size()
        .x
}

/// A key cap is sunk: a tray face with a dark line at its top; it cannot be pressed.
fn paint_cap(ui: &Ui, cell: Rect, cap: &Cap) {
    let painter = ui.painter();
    match cap {
        Cap::Or => {
            painter.text(
                cell.center(),
                Align2::CENTER_CENTER,
                "or",
                fonts::text(HEAD_SIZE),
                SOFT,
            );
        }
        Cap::Dash => {
            painter.text(
                cell.center(),
                Align2::CENTER_CENTER,
                "–",
                fonts::text(HEAD_SIZE),
                SOFT,
            );
        }
        Cap::Word(_) | Cap::Icon(_) => {
            let face = Rect::from_center_size(cell.center(), vec2(cell.width(), CAP_HEIGHT));
            painter.rect_filled(face, corners(CAP_RADIUS), TRAY);
            painter.hline(
                face.x_range().expand(-CAP_RADIUS * 0.5),
                face.top() + 1.0,
                Stroke::new(2.0, CAP_EDGE),
            );
            match cap {
                Cap::Word(word) => {
                    painter.text(
                        face.center(),
                        Align2::CENTER_CENTER,
                        word,
                        fonts::text(CAP_SIZE),
                        TEXT,
                    );
                }
                Cap::Icon(name) => key::picture(painter, face.center(), name, 16.0, TEXT),
                Cap::Or | Cap::Dash => {}
            }
        }
    }
}

fn group_gestures(ui: &mut Ui, group: &GestureGroup, first: bool) {
    heading(ui, group.name, first);
    for gesture in group.gestures {
        let (rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), GESTURE_ROW), Sense::hover());
        let well = Rect::from_min_size(
            pos2(rect.left(), rect.center().y - GESTURE_WELL / 2.0),
            vec2(GESTURE_WELL, GESTURE_WELL),
        );
        ui.painter().rect_filled(well, corners(10.0), TRAY);
        paint_drawing(ui.painter(), well.shrink(5.0), gesture.drawing);
        ui.painter().text(
            pos2(well.right() + 12.0, rect.center().y),
            Align2::LEFT_CENTER,
            gesture.words,
            fonts::text(WORDS_SIZE),
            TEXT,
        );
    }
}

/// A small drawing of a gesture: fingers as filled circles, the movement as lines
/// and arrows, drawn in a square of 40 units.
fn paint_drawing(painter: &egui::Painter, rect: Rect, drawing: Drawing) {
    let at = |x: f32, y: f32| {
        pos2(
            rect.left() + x / 40.0 * rect.width(),
            rect.top() + y / 40.0 * rect.height(),
        )
    };
    let scale = rect.width() / 40.0;
    let finger = |x: f32, y: f32, r: f32| painter.circle_filled(at(x, y), r * scale, TEXT);
    let ring = |x: f32, y: f32, r: f32| {
        painter.circle_stroke(at(x, y), r * scale, Stroke::new(1.5 * scale, LINE_LIGHT))
    };
    let line = |points: &[(f32, f32)]| {
        let pts: Vec<Pos2> = points.iter().map(|(x, y)| at(*x, *y)).collect();
        painter.add(egui::Shape::line(pts, Stroke::new(2.0 * scale, TEXT)));
    };
    match drawing {
        Drawing::Swipe => {
            finger(12.0, 22.0, 4.5);
            line(&[(8.0, 9.0), (32.0, 9.0)]);
            line(&[(26.0, 4.0), (32.0, 9.0), (26.0, 14.0)]);
        }
        Drawing::Hold => {
            finger(20.0, 20.0, 4.5);
            ring(20.0, 20.0, 14.0);
        }
        Drawing::Wheel => {
            finger(20.0, 20.0, 4.5);
            line(&[(5.0, 34.0), (35.0, 34.0)]);
            line(&[(9.0, 30.0), (5.0, 34.0), (9.0, 38.0)]);
            line(&[(31.0, 30.0), (35.0, 34.0), (31.0, 38.0)]);
        }
        Drawing::List => {
            finger(20.0, 10.0, 4.5);
            line(&[(20.0, 20.0), (20.0, 34.0)]);
            line(&[(14.0, 28.0), (20.0, 34.0), (26.0, 28.0)]);
        }
        Drawing::Slide => {
            finger(10.0, 30.0, 4.5);
            line(&[(18.0, 22.0), (30.0, 10.0)]);
            line(&[(22.0, 10.0), (30.0, 10.0), (30.0, 18.0)]);
        }
        Drawing::Tap => {
            finger(20.0, 20.0, 4.5);
            ring(20.0, 20.0, 14.0);
        }
        Drawing::TwoTap => {
            finger(13.0, 20.0, 4.5);
            finger(27.0, 20.0, 4.5);
        }
        Drawing::Scroll => {
            finger(14.0, 28.0, 4.0);
            finger(26.0, 28.0, 4.0);
            line(&[(20.0, 14.0), (20.0, 3.0)]);
            line(&[(15.0, 8.0), (20.0, 3.0), (25.0, 8.0)]);
        }
        Drawing::Three => {
            finger(12.0, 26.0, 3.5);
            finger(20.0, 26.0, 3.5);
            finger(28.0, 26.0, 3.5);
            line(&[(20.0, 18.0), (20.0, 4.0)]);
            line(&[(14.0, 10.0), (20.0, 4.0), (26.0, 10.0)]);
        }
        Drawing::Wake => {
            painter.rect_stroke(
                Rect::from_min_max(at(11.0, 5.0), at(29.0, 35.0)),
                corners(4.0 * scale),
                Stroke::new(2.0 * scale, TEXT),
                egui::StrokeKind::Inside,
            );
            finger(20.0, 20.0, 3.0);
        }
        Drawing::Icon(name) => {
            key::picture(painter, rect.center(), name, rect.width() * 0.8, TEXT);
        }
    }
}

/// The light line of a ring around a tap.
const LINE_LIGHT: Color32 = Color32::from_rgb(0x8E, 0x97, 0xAB);

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh frame with one key pressed.
    fn pressed(key: Key, modifiers: Modifiers) -> egui::Context {
        let ctx = egui::Context::default();
        ctx.begin_pass(egui::RawInput {
            events: vec![egui::Event::Key {
                key,
                physical_key: Some(key),
                pressed: true,
                repeat: false,
                modifiers,
            }],
            ..egui::RawInput::default()
        });
        ctx
    }

    /// ? opens the sheet; Esc closes it again.
    #[test]
    fn a_question_mark_opens_the_sheet_and_escape_closes_it() {
        let mut sheet = Sheet::default();
        take_keys(&pressed(Key::Slash, Modifiers::SHIFT), &mut sheet, false);
        assert!(sheet.open);
        take_keys(&pressed(Key::Escape, Modifiers::NONE), &mut sheet, false);
        assert!(!sheet.open);
    }

    /// While something is blocked, ? and F1 do nothing and the sheet stays shut.
    #[test]
    fn nothing_opens_the_sheet_while_it_is_blocked() {
        let mut sheet = Sheet::default();
        take_keys(&pressed(Key::F1, Modifiers::NONE), &mut sheet, true);
        assert!(!sheet.open);
        take_keys(&pressed(Key::F1, Modifiers::NONE), &mut sheet, false);
        assert!(sheet.open, "F1 opens it once nothing blocks it");
    }
}
