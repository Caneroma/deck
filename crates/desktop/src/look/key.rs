//! The raised button: one painter for every key of the PC window.
//!
//! A key is a face standing on its side. The side stays put and the face
//! travels down into it: fully down (flat) when disabled, a finger's depth
//! while pressed, half down while on, and level at rest. A press acts on
//! release over the key; sliding off cancels, coming back presses again.
//! Enter and Space act like a finger, on release.

use eframe::egui::{
    self, Align2, Color32, Context, CornerRadius, CursorIcon, Event, EventFilter, FontId, Id,
    Key as KeyCode, Painter, PointerButton, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui,
    Vec2, WidgetInfo, pos2, vec2,
};

use super::colors::{
    self, CORAL, DONE, FAILED, FAILED_FACE, FAILED_SIDE, INK, LAMP, LAMP_OFF, MIC_DARK, MIC_MUTED,
    RUNNING, SECOND_LINE, SLATE, SOFT, TEXT, Tint, dim, mix, white_at,
};
use super::fonts;
use super::icons;
use super::motion::{self, EASE, EASE_IN_OUT, POP};

/// Side height and corner radius of a kind of key.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub lip: f32,
    pub radius: f32,
}

/// A deck key on the PC: 6px side, 15px corners.
pub const DECK: Shape = Shape {
    lip: 6.0,
    radius: 15.0,
};
/// An ordinary button: 4px side, 12px corners.
pub const BUTTON: Shape = Shape {
    lip: 4.0,
    radius: 12.0,
};
/// A keycap of the shortcut words: 3px side, 9px corners.
pub const KEYCAP: Shape = Shape {
    lip: 3.0,
    radius: 9.0,
};

/// The colours of a face at rest and, when it can be lit, its bright form.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Skin {
    pub face: Color32,
    pub side: Color32,
    pub lit: Option<Lit>,
}

/// The colours of a lit face: the bright face and its side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lit {
    pub face: Color32,
    pub side: Color32,
}

impl Skin {
    /// A button colour: deep at rest, bright and lit when lit.
    pub fn tint(tint: Tint) -> Self {
        Self {
            face: tint.deep,
            side: tint.side,
            lit: Some(Lit {
                face: tint.bright,
                side: tint.lit_side(),
            }),
        }
    }

    /// Fixed colours with no lit form.
    pub fn plain(face: Color32, side: Color32) -> Self {
        Self {
            face,
            side,
            lit: None,
        }
    }

    /// A failed button: white with a grey side, until it is pressed again.
    pub fn failed() -> Self {
        Self::plain(FAILED_FACE, FAILED_SIDE)
    }
}

/// What a key is and how it looks now.
#[derive(Clone, Debug, PartialEq)]
pub struct KeySpec {
    pub id: Id,
    /// The name a screen reader says.
    pub name: String,
    /// The whole key, side included.
    pub size: Vec2,
    pub shape: Shape,
    pub skin: Skin,
    /// Bright face and ink text (only when the skin has a lit form).
    pub lit: bool,
    /// Half down: a thing that is on.
    pub on: bool,
    /// The outline of the chosen one, 3px outside.
    pub chosen: bool,
    pub enabled: bool,
    /// For a control that stays on or off: whether it is on, for screen readers.
    pub selected: Option<bool>,
    /// Shown as held down, as a finger on it would show. A real press sets it too.
    pub held: bool,
}

/// The face of a key as a painter sees it: where its cap is and how it stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    pub rect: Rect,
    /// The lit share of the face, 0 to 1.
    pub lit: f32,
    /// Disabled: flat and grey.
    pub flat: bool,
    /// The finger is on it: its face is a little darker.
    pub pressed: bool,
}

impl Face {
    /// The text colour on this face: ink when lit, soft when flat.
    pub fn text(&self) -> Color32 {
        if self.flat {
            SOFT
        } else if self.lit > 0.5 {
            INK
        } else {
            TEXT
        }
    }
}

/// One frame of a key: whether it acted (once, on release) and its response.
pub struct Hit {
    pub acted: bool,
    pub response: Response,
}

/// Lays out and paints one key, then runs its press. `content` paints the
/// picture, words and lamp on the face.
pub fn key(ui: &mut Ui, spec: &KeySpec, content: impl FnOnce(&Painter, &Face)) -> Hit {
    let sense = if spec.enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    key_with_sense(ui, spec, sense, content)
}

/// `key`, with the sense the key listens for: a dragged key needs `click_and_drag`.
pub fn key_with_sense(
    ui: &mut Ui,
    spec: &KeySpec,
    sense: Sense,
    content: impl FnOnce(&Painter, &Face),
) -> Hit {
    key_as(ui, spec, sense, egui::Role::Button, content)
}

/// `key_with_sense` for a key a screen reader should know as something else than a button.
pub fn key_as(
    ui: &mut Ui,
    spec: &KeySpec,
    sense: Sense,
    role: egui::Role,
    content: impl FnOnce(&Painter, &Face),
) -> Hit {
    let (rect, _) = ui.allocate_exact_size(spec.size, Sense::hover());
    let response = ui.interact(rect, spec.id, sense);
    let (acted, pressed) = press(ui, spec.id, spec.enabled, &response);
    let pressed = pressed || (spec.enabled && spec.held);

    let lip = spec.shape.lip;
    let travel_to = if !spec.enabled {
        lip
    } else if pressed {
        lip - 1.0
    } else if spec.on {
        lip / 2.0
    } else {
        0.0
    };
    let travel = motion::tween(ui, spec.id.with("travel"), travel_to, |down| {
        if down { (0.04, EASE) } else { (0.2, POP) }
    });
    let lit = match spec.skin.lit {
        Some(_) => motion::tween(ui, spec.id.with("lit"), f32::from(spec.lit), |_| {
            (0.12, EASE)
        }),
        None => 0.0,
    };

    let (face, side) = if !spec.enabled {
        (colors::AWAY_FACE, colors::AWAY_FACE)
    } else {
        match spec.skin.lit {
            Some(bright) => (
                mix(spec.skin.face, bright.face, lit),
                mix(spec.skin.side, bright.side, lit),
            ),
            None => (spec.skin.face, spec.skin.side),
        }
    };
    let face = if pressed { dim(face, 0.88) } else { face };

    let painter = ui.painter().clone();
    let radius = spec.shape.radius;
    let cap = Rect::from_min_size(
        pos2(rect.left(), rect.top() + travel),
        vec2(rect.width(), rect.height() - lip),
    );
    let side_rect = Rect::from_min_max(pos2(rect.left(), rect.top() + lip), rect.max);
    painter.rect_filled(side_rect, corners(radius), side);
    let highlight = spec.enabled.then_some(14.0 + (40.0 - 14.0) * lit);
    paint_face(&painter, cap, radius, face, highlight);

    let focused = spec.enabled && response.has_focus() && keyboard_in_use(ui);
    if spec.chosen || focused {
        // The ring stands 3px outside the key and is clipped where the place it is in
        // ends (the deck's tray, a list): it never runs over what lies beyond that edge.
        outline(&painter, rect, radius);
    }
    let name = spec.name.clone();
    let (enabled, selected) = (spec.enabled, spec.selected);
    response.widget_info(|| match selected {
        Some(on) => WidgetInfo::selected(role, enabled, on, name.clone()),
        None => WidgetInfo::labeled(role, enabled, name.clone()),
    });
    let response = if spec.enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    };

    content(
        &painter,
        &Face {
            rect: cap,
            lit,
            flat: !spec.enabled,
            pressed,
        },
    );
    Hit { acted, response }
}

/// Acts on release over the key (pointer), or on release of Enter or Space while
/// the key has the focus. Also says whether the key is pressed down now.
pub fn press(ui: &Ui, id: Id, enabled: bool, response: &Response) -> (bool, bool) {
    let held_id = id.with("held");
    let (typed_down, typed_up) = ui.input(|i| {
        (
            i.key_pressed(KeyCode::Enter) || i.key_pressed(KeyCode::Space),
            i.key_released(KeyCode::Enter) || i.key_released(KeyCode::Space),
        )
    });
    let mut held = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(held_id))
        .unwrap_or(false);
    let mut acted = false;
    if !enabled || !response.has_focus() {
        held = false;
    } else {
        if typed_down {
            held = true;
        }
        if typed_up && held {
            held = false;
            acted = true;
        }
    }
    if enabled {
        if response.clicked_by(PointerButton::Primary) {
            acted = true;
        }
        // A screen reader's click arrives with neither a pointer nor a key.
        if response.clicked() && !response.clicked_by(PointerButton::Primary) && !typed_down {
            acted = true;
        }
    }
    let pointer_down = response.is_pointer_button_down_on() && response.hovered();
    let pressed = enabled && (pointer_down || held);
    ui.ctx().data_mut(|d| d.insert_temp(held_id, held));
    (acted, pressed)
}

/// Keeps the arrow keys for a focused widget that moves its own choice with
/// them, so that egui does not also move the focus to another widget.
pub fn keep_arrows(ui: &Ui, response: &Response) {
    if response.has_focus() {
        let filter = EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            ..Default::default()
        };
        ui.ctx()
            .memory_mut(|m| m.set_focus_lock_filter(response.id, filter));
    }
}

/// The keyboard of a question with its answers side by side: it starts on
/// `answers[take]` when the question appears, the arrows go from one answer to
/// the other, and Enter takes the one with the focus. Call it after the answers
/// are drawn.
pub fn answers(ui: &Ui, answers: &[Id], take: Option<usize>) {
    if let Some(id) = take.and_then(|index| answers.get(index)) {
        ui.ctx().memory_mut(|m| m.request_focus(*id));
        return;
    }
    let focused = ui.ctx().memory(|m| m.focused());
    let Some(at) = answers.iter().position(|id| Some(*id) == focused) else {
        return;
    };
    let step: isize = ui.input(|i| {
        if i.key_pressed(KeyCode::ArrowLeft) || i.key_pressed(KeyCode::ArrowUp) {
            -1
        } else if i.key_pressed(KeyCode::ArrowRight) || i.key_pressed(KeyCode::ArrowDown) {
            1
        } else {
            0
        }
    });
    if step != 0 {
        let to = at.saturating_add_signed(step).min(answers.len() - 1);
        ui.ctx().memory_mut(|m| {
            m.move_focus(egui::FocusDirection::None);
            m.request_focus(answers[to]);
        });
    }
}

/// Whether the last input came from the keyboard. The focus ring shows only then,
/// as the `:focus-visible` rule does: a key pressed means keyboard, a
/// pointer press means pointer.
pub fn keyboard_in_use(ui: &Ui) -> bool {
    note_input(ui.ctx());
    ui.ctx()
        .data(|d| d.get_temp::<bool>(mode_id()))
        .unwrap_or(false)
}

/// The id the keyboard mode is kept under, from one frame to the next.
fn mode_id() -> Id {
    Id::NULL.with("look::keyboard-in-use")
}

/// Keeps the keyboard mode up to date from this frame's input: a key pressed
/// means the keyboard, a pointer press the pointer. It is called before anything
/// takes the keys of the frame (the way's steering does), so a key taken there
/// still counts.
pub fn note_input(ctx: &Context) {
    let (typed, pointed) = ctx.input(|i| {
        (
            i.events
                .iter()
                .any(|e| matches!(e, Event::Key { pressed: true, .. })),
            i.pointer.any_pressed(),
        )
    });
    let mut mode = ctx.data(|d| d.get_temp::<bool>(mode_id())).unwrap_or(false);
    if typed {
        mode = true;
    } else if pointed {
        mode = false;
    }
    ctx.data_mut(|d| d.insert_temp(mode_id(), mode));
}

pub fn corners(radius: f32) -> CornerRadius {
    CornerRadius::same(radius.round() as u8)
}

/// The face: its colour, and the 1.5px edge highlight inside its top. The
/// highlight is a white layer over the whole face, with the face painted again
/// 1.5px lower, which leaves only the band at the top showing.
pub fn paint_face(
    painter: &Painter,
    cap: Rect,
    radius: f32,
    face: Color32,
    highlight: Option<f32>,
) {
    painter.rect_filled(cap, corners(radius), face);
    let Some(percent) = highlight else {
        return;
    };
    painter.rect_filled(cap, corners(radius), white_at(percent));
    let below_edge = Rect::from_min_max(cap.min + vec2(0.0, 1.5), cap.max);
    painter.rect_filled(below_edge, corners(radius), face);
}

/// The outline of a chosen key, or the focus ring: 3px, 3px outside the key.
pub fn outline(painter: &Painter, rect: Rect, radius: f32) {
    painter.rect_stroke(
        rect.expand(3.0),
        corners(radius + 3.0),
        Stroke::new(3.0, TEXT),
        StrokeKind::Outside,
    );
}

/// Paints the picture `name` centred on `center`, `size` points high and wide.
/// A name the picture font does not have draws nothing.
pub fn picture(painter: &Painter, center: Pos2, name: &str, size: f32, colour: Color32) {
    if let Some(glyph) = icons::glyph(name) {
        painter.text(
            center,
            Align2::CENTER_CENTER,
            glyph,
            fonts::icon(size),
            colour,
        );
    }
}

/// Paints one line of words from `at`, top left, and returns its width.
fn draw_words(painter: &Painter, at: Pos2, text: &str, font: FontId, colour: Color32) -> f32 {
    let galley = painter.layout_no_wrap(text.to_owned(), font, colour);
    let width = galley.size().x;
    painter.galley(at, galley, colour);
    width
}

fn words_width(painter: &Painter, text: &str, font: FontId) -> f32 {
    painter.layout_no_wrap(text.to_owned(), font, TEXT).size().x
}

/// How wide an ordinary button's face is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Width {
    /// The picture and the words with 16px on each side, at least 44px high.
    Fit,
    /// 46 wide and 44 high, for a picture alone.
    Square,
    /// An exact face in pixels: colour swatches and picks.
    Exact(f32, f32),
}

/// An ordinary button.
#[derive(Clone, Debug, PartialEq)]
pub struct Button<'a> {
    pub id: Id,
    pub name: &'a str,
    pub words: Option<&'a str>,
    pub picture: Option<&'a str>,
    pub tint: Tint,
    /// The bright face with ink text: the main thing to press, or a choice made.
    pub lit: bool,
    /// Half down: switched on. Only read when `selected` is set.
    pub on: bool,
    /// A stays-on control: whether it is on, for screen readers.
    pub selected: Option<bool>,
    pub enabled: bool,
    pub width: Width,
    /// The size of its words; `BUTTON_WORDS` unless a narrow place asks for less.
    pub words_size: f32,
    /// Shown as held down (see `KeySpec::held`).
    pub held: bool,
}

impl<'a> Button<'a> {
    /// A slate, enabled button named `name`, with words and no picture.
    pub fn new(id: Id, name: &'a str) -> Self {
        Self {
            id,
            name,
            words: Some(name),
            picture: None,
            tint: SLATE,
            lit: false,
            on: false,
            selected: None,
            enabled: true,
            width: Width::Fit,
            words_size: BUTTON_WORDS,
            held: false,
        }
    }
}

const BUTTON_WORDS: f32 = 15.0;
const BUTTON_PICTURE: f32 = 20.0;
const BUTTON_GAP: f32 = 8.0;
const BUTTON_PADDING: f32 = 16.0;
const BUTTON_FACE_HEIGHT: f32 = 44.0;

/// Shows an ordinary button and reports whether it acted.
pub fn button(ui: &mut Ui, b: &Button) -> Hit {
    let (face_w, face_h) = match b.width {
        Width::Square => (46.0, BUTTON_FACE_HEIGHT),
        Width::Exact(w, h) => (w, h),
        Width::Fit => {
            let text_w = b.words.map_or(0.0, |w| {
                words_width(ui.painter(), w, fonts::medium(b.words_size))
            });
            let picture_w = if b.picture.is_some() {
                BUTTON_PICTURE + BUTTON_GAP
            } else {
                0.0
            };
            (
                2.0 * BUTTON_PADDING + picture_w + text_w,
                BUTTON_FACE_HEIGHT,
            )
        }
    };
    let spec = KeySpec {
        id: b.id,
        name: b.name.to_owned(),
        size: vec2(face_w, face_h + BUTTON.lip),
        shape: BUTTON,
        skin: Skin::tint(b.tint),
        lit: b.lit,
        on: b.on,
        chosen: false,
        enabled: b.enabled,
        selected: b.selected,
        held: b.held,
    };
    let (picture_name, words) = (b.picture, b.words);
    let square = matches!(b.width, Width::Square);
    let words_size = b.words_size;
    key(ui, &spec, |painter, face| {
        let colour = face.text();
        let centre = face.rect.center();
        let font = fonts::medium(words_size);
        let text_w = words.map_or(0.0, |w| words_width(painter, w, font.clone()));
        let picture_w = if picture_name.is_some() {
            BUTTON_PICTURE + BUTTON_GAP
        } else {
            0.0
        };
        let mut x = if square {
            centre.x - BUTTON_PICTURE / 2.0
        } else {
            centre.x - (picture_w + text_w) / 2.0
        };
        if let Some(name) = picture_name {
            picture(
                painter,
                pos2(x + BUTTON_PICTURE / 2.0, centre.y),
                name,
                BUTTON_PICTURE,
                colour,
            );
            x += picture_w;
        }
        if let Some(text) = words {
            let galley = painter.layout_no_wrap(text.to_owned(), font, colour);
            let at = pos2(x, centre.y - galley.size().y / 2.0);
            painter.galley(at, galley, colour);
        }
    })
}

/// The lamp of a deck key, in all its forms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lamp {
    /// Small and red with a glow: on.
    On,
    /// Small and dark: off, or not known.
    Off,
    /// A dark slot with an amber bar sliding to and fro: running, as a script is.
    Running,
    /// The same slot for a program that is opening: its bar stands still at the left end when motion is reduced.
    Opening,
    /// Small and amber with a glow, standing still: a program that is open.
    Open,
    /// A solid green slot: done.
    Done,
    /// A striped white and ink slot: failed.
    Failed,
    /// Small, ink, with a red ring: a muted microphone.
    Warned,
}

impl Lamp {
    /// Whether the lamp is the 34px slot rather than the small round one.
    fn is_slot(self) -> bool {
        matches!(
            self,
            Lamp::Running | Lamp::Opening | Lamp::Done | Lamp::Failed
        )
    }
}

/// Whether the amber bar of a lamp moves. A script's always does; an opening
/// program's does unless motion is reduced, and then it stands in its slot.
pub fn bar_moves(lamp: Option<Lamp>, reduced: bool) -> bool {
    match lamp {
        Some(Lamp::Running) => true,
        Some(Lamp::Opening) => !reduced,
        _ => false,
    }
}

/// What a key says to a screen reader: its name, and its words when it has some, as "Game, Running".
pub fn accessible_name(name: &str, word: &str) -> String {
    if word.is_empty() {
        name.to_owned()
    } else {
        format!("{name}, {word}")
    }
}

/// What a deck key shows: its picture, name, second line, lamp and microphone level.
#[derive(Clone, Debug, PartialEq)]
pub struct DeckKey<'a> {
    pub id: Id,
    pub name: &'a str,
    pub picture: &'a str,
    pub tint: Tint,
    /// Replaces the tint's colours: failed, needs you, muted.
    pub skin: Option<Skin>,
    /// The second line: words, then the time.
    pub word: &'a str,
    pub time: &'a str,
    /// The lamp, or none when the key has no lamp.
    pub lamp: Option<Lamp>,
    /// Microphone level: lit lamps out of the total (5 on a key, 10 on a wide one).
    pub level: Option<(u8, u8)>,
    /// Bright face with ink text (the picture, name and words go ink).
    pub lit: bool,
    /// Half down: on.
    pub on: bool,
    /// The whole key's width, side included: the window's grid decides it.
    pub width: f32,
    pub enabled: bool,
    /// For a control that stays on or off: whether it is on, for screen readers.
    pub selected: Option<bool>,
    /// A failed key: its words and picture are red.
    pub failed: bool,
    /// Shown as held down (see `KeySpec::held`).
    pub held: bool,
}

/// A deck key on the PC is 90 high, side included, where no height is given. The deck gives
/// each key its tile's height.
pub const DECK_HEIGHT: f32 = 90.0;
/// A lifted deck key is this many times its size.
const DECK_LIFT: f32 = 1.04;
/// The padding of a deck key: top, right, bottom and left.
const DECK_PADDING: [f32; 4] = [9.0, 12.0, 7.0, 12.0];
const DECK_PICTURE: f32 = 26.0;
const DECK_NAME: f32 = 15.5;
/// The width of a deck key at which it has its full look; a narrower one (a small
/// window) takes the steps of the phone's tiles (design section 5, "Tiles").
const DECK_FULL_WIDTH: f32 = 128.0;
/// The smallest a name's letters get.
const NAME_LEAST: f32 = 12.0;
/// A name with a word too long for its key.
const SMALL_NAME_SIDE: f32 = 6.0;
const DECK_WORDS: f32 = 13.0;
/// The second line is 1.3 times its size, with 2px above it when open.
const DECK_WORDS_LINE: f32 = DECK_WORDS * 1.3;
const DECK_WORDS_GAP: f32 = 2.0;

/// What a deck key does beyond its content: whether it is the chosen one, and whether it can be dragged.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DeckOptions {
    /// The chosen key has a light outline 3px outside it.
    pub chosen: bool,
    /// The key reports drags (the window moves it with the pointer).
    pub draggable: bool,
    /// The key is lifted: 4% larger, as a button is while it is dragged.
    pub lift: bool,
    /// Only shown: it takes no press and not the keyboard.
    pub still: bool,
    /// Its height, side included, where it is not the deck's own.
    pub height: Option<f32>,
}

/// `deck_key` with its options.
pub fn deck_key_with(ui: &mut Ui, d: &DeckKey, options: DeckOptions) -> Hit {
    let has_words = !d.word.is_empty() || !d.time.is_empty();
    let open = motion::tween(ui, d.id.with("words"), f32::from(has_words), |_| {
        (0.2, EASE)
    });
    let skin = d.skin.unwrap_or_else(|| Skin::tint(d.tint));
    let grow = if options.lift { DECK_LIFT } else { 1.0 };
    let spec = KeySpec {
        id: d.id,
        name: accessible_name(d.name, d.word),
        size: vec2(d.width * grow, options.height.unwrap_or(DECK_HEIGHT) * grow),
        shape: DECK,
        skin,
        lit: d.lit,
        on: d.on,
        chosen: options.chosen,
        enabled: d.enabled,
        selected: d.selected,
        held: d.held,
    };
    let sense = if options.still {
        Sense::hover()
    } else if d.enabled && options.draggable {
        Sense::click_and_drag()
    } else if d.enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    // A moving bar moves on its own, so it asks for the next frame. A program
    // can be open for hours: behind another window the lamp only moves with the
    // frames the window draws anyway.
    let bar = if bar_moves(d.lamp, motion::reduced()) {
        let now = ui.input(|i| i.time) as f32;
        if ui.input(|i| i.viewport().focused != Some(false)) {
            ui.ctx().request_repaint();
        }
        running_bar_offset(now)
    } else {
        0.0
    };
    let d = d.clone();
    key_with_sense(ui, &spec, sense, |painter, face| {
        paint_deck_face(painter, face, &d, open, bar)
    })
}

/// The parts of a deck key on a key `width` wide: its padding (top, right, bottom,
/// left), its picture, its name's letters and how many lines the name may take.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Steps {
    pad: [f32; 4],
    picture: f32,
    name: f32,
    lines: usize,
}

fn steps(width: f32) -> Steps {
    if width >= DECK_FULL_WIDTH {
        return Steps {
            pad: DECK_PADDING,
            picture: DECK_PICTURE,
            name: DECK_NAME,
            lines: 2,
        };
    }
    let (pad, picture, name, lines) = if width >= 84.0 {
        (9.0, 22.0, if width >= 90.0 { 13.0 } else { 12.5 }, 2)
    } else if width >= 76.0 {
        (7.0, 20.0, 12.5, 2)
    } else if width >= 66.0 {
        (6.0, 18.0, NAME_LEAST, 2)
    } else {
        (6.0, 16.0, NAME_LEAST, 1)
    };
    Steps {
        pad: [pad; 4],
        picture,
        name,
        lines,
    }
}

fn paint_deck_face(painter: &Painter, face: &Face, d: &DeckKey, open: f32, bar: f32) {
    let cap = face.rect;
    let parts = steps(cap.width());
    let [top, _, bottom, left] = parts.pad;
    let picture_size = parts.picture;
    // A failed key keeps its ink words on its white face.
    let text = if d.failed && !face.flat {
        INK
    } else {
        face.text()
    };
    let picture_colour = if face.flat {
        SOFT
    } else if d.failed {
        FAILED
    } else if face.lit > 0.5 {
        INK
    } else {
        d.tint.bright
    };
    picture(
        painter,
        pos2(
            cap.left() + left + picture_size / 2.0,
            cap.top() + top + picture_size / 2.0,
        ),
        d.picture,
        picture_size,
        picture_colour,
    );
    if let Some(lamp) = d.lamp {
        let width = if lamp.is_slot() { 34.0 } else { 15.0 };
        let inset = lamp_inset(cap.width());
        let at = Rect::from_min_size(
            pos2(cap.right() - inset - width, cap.top() + inset),
            vec2(width, 15.0),
        );
        paint_lamp(painter, at, lamp, bar);
    }
    if let Some((lit, of)) = d.level {
        paint_level(painter, cap, lit, of, d.lamp == Some(Lamp::Warned));
    }

    // The name sits above the second line, which takes its height as it opens.
    let words_height = (DECK_WORDS_LINE + DECK_WORDS_GAP) * open;
    let (name_size, name_side) = name_fit(painter, d.name, cap.width());
    let name_bottom = cap.bottom() - bottom - words_height;
    // Its room is between the picture and the second line; a name takes no more lines than that holds.
    let room = name_bottom - (cap.top() + top + picture_size + NAME_GAP);
    let lines = lines_for(room, parts.lines, name_size);
    let galley = name_galley(
        painter,
        d.name,
        name_size,
        name_side,
        cap.width(),
        text,
        lines,
    );
    painter.galley(
        pos2(cap.left() + name_side, name_bottom - galley.size().y),
        galley,
        text,
    );

    if open > 0.001 {
        let words_colour = if face.flat {
            SOFT
        } else if d.failed {
            FAILED
        } else if face.lit > 0.5 {
            INK
        } else {
            SECOND_LINE
        };
        let at = pos2(cap.left() + left, cap.bottom() - bottom - DECK_WORDS_LINE);
        let mut x = at.x;
        let font = if d.failed {
            fonts::medium(DECK_WORDS)
        } else {
            fonts::text(DECK_WORDS)
        };
        // Where the word and the time do not fit together, the time stays.
        let both = !d.word.is_empty() && !d.time.is_empty();
        let room = cap.width() - 2.0 * left;
        let fits = !both
            || words_width(painter, d.word, font.clone())
                + 4.0
                + words_width(painter, d.time, fonts::text(DECK_WORDS))
                <= room;
        if !d.word.is_empty() && fits {
            x += draw_words(painter, at, d.word, font, words_colour) + 4.0;
        }
        if !d.time.is_empty() {
            draw_words(
                painter,
                pos2(x, at.y),
                d.time,
                fonts::text(DECK_WORDS),
                words_colour,
            );
        }
    }
}

/// The size of a deck key's name and its room at each side, on a key `width`
/// wide: smaller, with less room, when one of its words would otherwise break, and
/// never under `NAME_LEAST`.
fn name_fit(painter: &Painter, name: &str, width: f32) -> (f32, f32) {
    let parts = steps(width);
    let side = parts.pad[1];
    let fits = name
        .split_whitespace()
        .all(|word| words_width(painter, word, fonts::medium(parts.name)) <= width - 2.0 * side);
    if fits {
        (parts.name, side)
    } else {
        (NAME_LEAST.min(parts.name), SMALL_NAME_SIDE)
    }
}

/// The room between a lamp and the edges of its key: 9 points on a key under 100
/// wide, else 11. The lamp keeps its size.
fn lamp_inset(width: f32) -> f32 {
    if width < 100.0 { 9.0 } else { 11.0 }
}

/// The room between a picture and the name under it.
const NAME_GAP: f32 = 4.0;

/// How many lines a name of `size` takes in `room` points of height: at most `most`,
/// at least one.
fn lines_for(room: f32, most: usize, size: f32) -> usize {
    let line = size * 1.25;
    ((room / line).floor().max(1.0) as usize).min(most)
}

/// The name in at most `lines` lines of whole words; what does not fit is cut with "…".
fn name_galley(
    painter: &Painter,
    name: &str,
    size: f32,
    side: f32,
    width: f32,
    colour: Color32,
    lines: usize,
) -> std::sync::Arc<eframe::egui::Galley> {
    let mut job = eframe::egui::text::LayoutJob::simple(
        name.to_owned(),
        fonts::medium(size),
        colour,
        width - 2.0 * side,
    );
    job.wrap.max_rows = lines.max(1);
    job.wrap.overflow_character = Some('…');
    painter.layout_job(job)
}

/// Where the amber bar of a running lamp is, from 0 to 16 points: it goes to and
/// fro in 0.7 s each way, easing in and out.
pub fn running_bar_offset(now: f32) -> f32 {
    let cycle = (now / 0.7).rem_euclid(2.0);
    let phase = if cycle <= 1.0 { cycle } else { 2.0 - cycle };
    EASE_IN_OUT.at(phase) * 16.0
}

/// Paints a lamp in the box `at`: a 15px round lamp, or a 34px slot.
pub fn paint_lamp(painter: &Painter, at: Rect, lamp: Lamp, bar: f32) {
    if !lamp.is_slot() {
        let (ring, inside) = match lamp {
            Lamp::Warned => (CORAL.bright, INK),
            Lamp::Open => (INK, RUNNING),
            _ => (INK, if lamp == Lamp::On { LAMP } else { LAMP_OFF }),
        };
        let centre = at.center();
        // the glow of an on lamp is red at 60%, that of an open program amber at 50%
        let halo = match lamp {
            Lamp::On => Some(((255, 59, 47), 0.6)),
            Lamp::Open => Some(((255, 195, 77), 0.5)),
            _ => None,
        };
        if let Some(((red, green, blue), strength)) = halo {
            for step in (0..5).rev() {
                let alpha = (strength * 255.0 * (1.0 - step as f32 / 5.0)) as u8;
                let glow = Color32::from_rgba_unmultiplied(red, green, blue, alpha);
                painter.circle_filled(centre, 8.5 + 2.0 * step as f32, glow);
            }
        }
        painter.circle_filled(centre, 7.5, ring);
        painter.circle_filled(centre, 4.5, inside);
        return;
    }
    let pill = at;
    painter.rect_filled(pill, CornerRadius::same(8), INK);
    let core = pill.shrink(3.0);
    match lamp {
        Lamp::Running | Lamp::Opening => {
            let x = core.left() + bar;
            let slider = Rect::from_min_size(pos2(x, core.top()), vec2(12.0, core.height()));
            painter.rect_filled(slider, CornerRadius::same(4), RUNNING);
        }
        Lamp::Done => {
            painter.rect_filled(core, CornerRadius::same(4), DONE);
        }
        Lamp::Failed => {
            let mut x = core.left();
            while x < core.right() {
                let end = (x + 5.0).min(core.right());
                let stripe = Rect::from_min_max(pos2(x, core.top()), pos2(end, core.bottom()));
                painter.rect_filled(stripe, CornerRadius::ZERO, TEXT);
                x += 9.0;
            }
        }
        _ => {}
    }
}

/// The microphone level: a dark slot with `of` small lamps, the last two amber
/// when lit. `lit` of them are on; a muted microphone keeps them all dark.
fn paint_level(painter: &Painter, cap: Rect, lit: u8, of: u8, muted: bool) {
    let count = f32::from(of);
    let width = 10.0 + 5.0 * count + 3.0 * (count - 1.0);
    let slot = Rect::from_min_size(
        pos2(cap.right() - 32.0 - width, cap.top() + 11.0),
        vec2(width, 15.0),
    );
    painter.rect_filled(slot, CornerRadius::same(8), INK);
    for index in 0..of {
        let x = slot.left() + 5.0 + 2.5 + f32::from(index) * 8.0;
        let on = !muted && index < lit;
        let colour = if on {
            if index + 2 >= of { RUNNING } else { DONE }
        } else if muted {
            MIC_MUTED
        } else {
            MIC_DARK
        };
        painter.circle_filled(pos2(x, slot.center().y), 2.5, colour);
    }
}

/// A keycap: a shortcut word on a small raised key that cannot be pressed.
pub fn keycap(ui: &mut Ui, word: &str) -> Response {
    let font = fonts::text(14.0);
    let text_w = words_width(ui.painter(), word, font.clone());
    let width = (text_w + 16.0).max(34.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 34.0 + KEYCAP.lip), Sense::hover());
    let painter = ui.painter();
    let cap = Rect::from_min_size(rect.min, vec2(width, 34.0));
    let side = Rect::from_min_max(pos2(rect.left(), rect.top() + KEYCAP.lip), rect.max);
    painter.rect_filled(side, corners(KEYCAP.radius), colors::KEYCAP_SIDE);
    paint_face(painter, cap, KEYCAP.radius, colors::KEYCAP_FACE, Some(14.0));
    painter.text(cap.center(), Align2::CENTER_CENTER, word, font, TEXT);
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    use eframe::egui::{Area, FontDefinitions, Modifiers, RawInput, pos2 as at2};

    /// Where the test keys are drawn.
    const AT: Pos2 = Pos2::new(40.0, 30.0);

    /// A window without a screen, one frame at a time, on a clock that moves 1/60 s a frame.
    struct Window {
        ctx: egui::Context,
        time: f64,
    }

    impl Window {
        fn new() -> Self {
            let ctx = egui::Context::default();
            let mut fonts = FontDefinitions::default();
            fonts::add_to(&mut fonts);
            ctx.set_fonts(fonts);
            let mut window = Self { ctx, time: 0.0 };
            // An area is placed from its second frame on, so the first frame is spent here.
            window.frame(vec![], |_| {});
            window
        }

        /// Runs one frame with `events`; `body` draws into a child ui at AT.
        fn frame(&mut self, events: Vec<Event>, mut body: impl FnMut(&mut Ui)) {
            self.time += 1.0 / 60.0;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(at2(0.0, 0.0), vec2(600.0, 400.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let mut output = self.ctx.run_ui(input, |ui| {
                Area::new(Id::unique("test-area"))
                    .fixed_pos(AT)
                    .show(ui.ctx(), |ui| body(ui));
            });
            output.textures_delta.clear();
        }

        /// Draws `spec` in one frame and counts its acts in `acts`.
        fn key_frame(&mut self, spec: &KeySpec, events: Vec<Event>, acts: &Cell<u32>) {
            self.frame(events, |ui| {
                if key(ui, spec, |_, _| {}).acted {
                    acts.set(acts.get() + 1);
                }
            });
        }
    }

    fn pointer(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    fn typed(key: KeyCode, pressed: bool) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    fn inside() -> Pos2 {
        AT + vec2(60.0, 20.0)
    }

    fn outside() -> Pos2 {
        AT - vec2(30.0, 0.0)
    }

    fn spec(id: &str, enabled: bool) -> KeySpec {
        KeySpec {
            id: Id::unique(id),
            name: "Test key".to_owned(),
            size: vec2(120.0, 48.0),
            shape: BUTTON,
            skin: Skin::tint(SLATE),
            lit: false,
            on: false,
            chosen: false,
            enabled,
            selected: None,
            held: false,
        }
    }

    #[test]
    fn a_name_with_a_word_too_long_for_its_key_gets_smaller_letters_and_less_room_at_its_sides() {
        let w = Window::new();
        let mut fits = Vec::new();
        let mut output = w.ctx.run_ui(RawInput::default(), |ui| {
            for (name, width) in [
                ("Screenshot", 148.0),
                ("Music player and more", 100.0),
                ("Screenshot", 60.0),
            ] {
                fits.push(name_fit(ui.painter(), name, width));
            }
        });
        output.textures_delta.clear();
        // On a key 100 wide the phone's step gives 13 point letters; on one 60 wide, a
        // word that does not fit gets the smallest letters and the least room.
        assert_eq!(
            fits,
            [
                (DECK_NAME, DECK_PADDING[1]),
                (13.0, 9.0),
                (NAME_LEAST, SMALL_NAME_SIDE),
            ]
        );
    }

    #[test]
    fn a_small_key_takes_the_steps_of_the_phone_tiles() {
        assert_eq!(
            steps(78.0),
            Steps {
                pad: [7.0; 4],
                picture: 20.0,
                name: 12.5,
                lines: 2
            }
        );
        assert_eq!(steps(70.0).picture, 18.0);
        assert_eq!(
            steps(60.0),
            Steps {
                pad: [6.0; 4],
                picture: 16.0,
                name: 12.0,
                lines: 1
            }
        );
        assert_eq!(steps(DECK_FULL_WIDTH).picture, DECK_PICTURE);
    }

    #[test]
    fn a_lamp_stands_nine_from_the_edges_on_a_small_key() {
        assert_eq!(lamp_inset(78.0), 9.0);
        assert_eq!(lamp_inset(128.0), 11.0);
    }

    #[test]
    fn a_name_takes_no_more_lines_than_its_room_holds() {
        assert_eq!(lines_for(12.0, 2, 12.5), 1);
        assert_eq!(lines_for(32.0, 2, 12.5), 2);
        assert_eq!(
            lines_for(200.0, 2, 12.5),
            2,
            "never more than the steps allow"
        );
    }

    #[test]
    fn a_press_and_release_over_the_key_acts_once() {
        let mut w = Window::new();
        let acts = Cell::new(0);
        let s = spec("press", true);
        w.key_frame(&s, vec![Event::PointerMoved(inside())], &acts);
        w.key_frame(&s, vec![pointer(inside(), true)], &acts);
        assert_eq!(acts.get(), 0, "a press alone does not act");
        w.key_frame(&s, vec![pointer(inside(), false)], &acts);
        w.key_frame(&s, vec![], &acts);
        assert_eq!(acts.get(), 1);
    }

    #[test]
    fn sliding_off_cancels_and_coming_back_presses_again() {
        let mut w = Window::new();
        let acts = Cell::new(0);
        let s = spec("slide", true);
        w.key_frame(&s, vec![Event::PointerMoved(inside())], &acts);
        w.key_frame(&s, vec![pointer(inside(), true)], &acts);
        w.key_frame(&s, vec![Event::PointerMoved(outside())], &acts);
        w.key_frame(&s, vec![pointer(outside(), false)], &acts);
        assert_eq!(acts.get(), 0, "released outside must not act");
        w.key_frame(&s, vec![Event::PointerMoved(inside())], &acts);
        w.key_frame(&s, vec![pointer(inside(), true)], &acts);
        w.key_frame(&s, vec![pointer(inside(), false)], &acts);
        assert_eq!(acts.get(), 1);
    }

    #[test]
    fn enter_and_space_act_once_on_release_when_the_key_has_the_focus() {
        for (typed_key, id) in [(KeyCode::Enter, "enter"), (KeyCode::Space, "space")] {
            let mut w = Window::new();
            let acts = Cell::new(0);
            let s = spec(id, true);
            w.ctx.memory_mut(|m| m.request_focus(s.id));
            w.key_frame(&s, vec![], &acts);
            w.key_frame(&s, vec![typed(typed_key, true)], &acts);
            assert_eq!(acts.get(), 0, "{typed_key:?} down does not act");
            w.key_frame(&s, vec![typed(typed_key, false)], &acts);
            assert_eq!(acts.get(), 1, "{typed_key:?} up acts once");
        }
    }

    #[test]
    fn enter_without_the_focus_does_nothing() {
        let mut w = Window::new();
        let acts = Cell::new(0);
        let s = spec("unfocused", true);
        w.key_frame(&s, vec![typed(KeyCode::Enter, true)], &acts);
        w.key_frame(&s, vec![typed(KeyCode::Enter, false)], &acts);
        assert_eq!(acts.get(), 0);
    }

    #[test]
    fn a_disabled_key_does_nothing() {
        let mut w = Window::new();
        let acts = Cell::new(0);
        let s = spec("disabled", false);
        w.key_frame(&s, vec![Event::PointerMoved(inside())], &acts);
        w.key_frame(&s, vec![pointer(inside(), true)], &acts);
        w.key_frame(&s, vec![pointer(inside(), false)], &acts);
        assert_eq!(acts.get(), 0);
    }

    #[test]
    fn a_disabled_key_lies_flat_with_its_face_at_the_side_height() {
        let mut w = Window::new();
        let s = spec("flat", false);
        let mut travel = -1.0;
        w.frame(vec![], |ui| {
            key(ui, &s, |_, face| travel = face.rect.top() - AT.y);
        });
        assert_eq!(travel, s.shape.lip);
    }

    #[test]
    fn a_press_takes_the_face_down_to_one_pixel_short_of_the_side() {
        let mut w = Window::new();
        let acts = Cell::new(0);
        let s = spec("down", true);
        w.key_frame(&s, vec![Event::PointerMoved(inside())], &acts);
        w.key_frame(&s, vec![pointer(inside(), true)], &acts);
        // The press takes 0.04 s; six frames at 1/60 s are more than enough.
        for _ in 0..6 {
            w.key_frame(&s, vec![], &acts);
        }
        let mut top = -1.0;
        w.frame(vec![pointer(inside(), true)], |ui| {
            key(ui, &s, |_, face| top = face.rect.top() - AT.y);
        });
        assert!((top - (s.shape.lip - 1.0)).abs() < 0.01, "travel {top}");
    }

    /// A key the steering takes before any key is drawn still makes the keyboard the mode:
    /// the focus ring of the key that it moved to shows.
    #[test]
    fn a_key_taken_before_the_keys_are_drawn_still_makes_the_keyboard_the_mode() {
        use eframe::egui::{Context, Key, Modifiers, RawInput};
        let ctx = Context::default();
        let tab = Event::Key {
            key: Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let mut out = ctx.run_ui(
            RawInput {
                events: vec![tab],
                ..RawInput::default()
            },
            |ui| note_input(ui.ctx()),
        );
        out.textures_delta.clear();
        let mut mode = None;
        let mut out = ctx.run_ui(RawInput::default(), |ui| mode = Some(keyboard_in_use(ui)));
        out.textures_delta.clear();
        assert_eq!(mode, Some(true));
    }

    #[test]
    fn a_running_lamp_asks_for_frames_only_while_the_window_has_the_focus() {
        let waits = |focused: bool| {
            let ctx = egui::Context::default();
            let mut fonts = FontDefinitions::default();
            crate::look::fonts::add_to(&mut fonts);
            ctx.set_fonts(fonts);
            let key = DeckKey {
                id: egui::Id::unique("running"),
                name: "Game",
                picture: "star",
                tint: crate::look::colors::SLATE,
                skin: None,
                word: "",
                time: "0:05",
                lamp: Some(Lamp::Running),
                level: None,
                lit: false,
                on: false,
                width: 180.0,
                enabled: true,
                selected: None,
                failed: false,
                held: false,
            };
            let mut wait = std::time::Duration::ZERO;
            // The first frames ask for more on their own; the fifth has settled.
            for frame in 0..5 {
                let mut input = RawInput {
                    time: Some(f64::from(frame)),
                    focused,
                    ..Default::default()
                };
                input
                    .viewports
                    .entry(egui::ViewportId::ROOT)
                    .or_default()
                    .focused = Some(focused);
                let mut output = ctx.run_ui(input, |ui| {
                    deck_key_with(ui, &key, DeckOptions::default());
                });
                output.textures_delta.clear();
                wait = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            }
            wait
        };
        assert_eq!(waits(true), std::time::Duration::ZERO);
        assert!(waits(false) > std::time::Duration::from_secs(1));
    }

    #[test]
    fn on_a_key_too_narrow_for_the_word_and_the_time_the_word_goes() {
        let w = Window::new();
        for (width, expected) in [(180.0, vec!["Running", "1:02:33"]), (96.0, vec!["1:02:33"])] {
            let key = DeckKey {
                id: egui::Id::unique(("narrow", width as u32)),
                name: "Game",
                picture: "star",
                tint: crate::look::colors::SLATE,
                skin: None,
                word: "Running",
                time: "1:02:33",
                lamp: None,
                level: None,
                lit: false,
                on: false,
                width,
                enabled: true,
                selected: None,
                failed: false,
                held: false,
            };
            let mut output = w.ctx.run_ui(RawInput::default(), |ui| {
                deck_key_with(ui, &key, DeckOptions::default());
            });
            output.textures_delta.clear();
            let words: Vec<String> = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                    _ => None,
                })
                .filter(|text| expected.contains(&text.as_str()) || text == "Running")
                .collect();
            assert_eq!(words, expected, "{width}");
        }
    }

    #[test]
    fn an_opening_lamp_is_a_slot_whose_bar_stands_still_when_motion_is_reduced() {
        assert!(Lamp::Opening.is_slot());
        assert!(bar_moves(Some(Lamp::Running), true));
        assert!(bar_moves(Some(Lamp::Opening), false));
        assert!(!bar_moves(Some(Lamp::Opening), true));
        assert!(!bar_moves(Some(Lamp::Open), false));
        assert!(!bar_moves(None, false));
    }

    #[test]
    fn a_key_says_its_name_and_its_word_to_a_screen_reader() {
        assert_eq!(accessible_name("Game", "Opening"), "Game, Opening");
        assert_eq!(accessible_name("Game", "Running"), "Game, Running");
        assert_eq!(accessible_name("Game", ""), "Game");
    }

    #[test]
    fn the_running_bar_goes_to_and_fro_in_point_seven_seconds() {
        assert!(running_bar_offset(0.0) < 0.5);
        assert!((running_bar_offset(0.7) - 16.0).abs() < 0.5);
        assert!(running_bar_offset(1.4) < 0.5);
        for step in 0..60 {
            let x = running_bar_offset(step as f32 / 20.0);
            assert!((0.0..=16.0).contains(&x), "{x}");
        }
    }

    #[test]
    fn a_lit_face_is_bright_with_ink_text_and_a_stronger_edge() {
        let lit = Face {
            rect: Rect::NOTHING,
            lit: 1.0,
            flat: false,
            pressed: false,
        };
        assert_eq!(lit.text(), INK);
        assert_eq!(white_at(40.0).a(), 102);
        let flat = Face { flat: true, ..lit };
        assert_eq!(flat.text(), SOFT);
    }
}
