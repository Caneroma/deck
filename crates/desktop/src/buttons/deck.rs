//! The deck of the open page: the grid of buttons in the tray, its free places,
//! the dashed Add place and dragging a button (the keys are in `keyboard.rs`). A
//! drag lifts the button from 8 points on, it can be taken to any place, the
//! others make room as it passes, and it lands on a spring when let go (one
//! write to the file). Let go over another deck's tab, it moves to that deck.
//! Esc puts it back.

use deck_host::macros::MacroKind;
use deck_host::macros::places::Place;
use deck_host::macros::tiles::{self, Size, Tile};
use deck_host::macros::{MacroDefinition, MacroStore};
use deck_protocol::{Macro, MacroState, SwitchState};
use eframe::egui::{
    self, Align2, Color32, Id, Key, LayerId, Order, Pos2, Rect, ScrollArea, Sense, Shape, Stroke,
    Ui, UiBuilder, Vec2, emath::TSTransform, pos2, vec2,
};

use super::controls::Kind;
use super::deck_media;
use super::model::{self, Cell, Item, Status};
use super::places::{self, Cells};
use super::{ButtonsView, Snapshot, deck_controls, keyboard, ops};
use crate::look::colors::Tint;
use crate::look::colors::{
    AMBER, BLUE, CORAL, CYAN_TINT, DASHED, GREEN, SLATE, SOFT, TRAY, VIOLET,
};
use crate::look::fonts;
use crate::look::icons;
use crate::look::key::{self, DeckKey, DeckOptions, Lamp, Skin};
use crate::look::motion::{self, EASE, Spring, Tween};
use crate::macros::colour::nearest_colour;
use crate::macros::model::MacroForm;
use crate::macros::picture::picture_for;

/// The tray's padding, the room above an empty page's line, and how far a press travels before a lift.
const TRAY_PAD: f32 = 12.0;
const EMPTY_LINE: f32 = 32.0;
const DRAG_START: f32 = 8.0;
/// How far the others take to make room, and the landing spring's damping and response.
const SHIFT_SECS: f32 = 0.24;
const LAND_DAMPING: f32 = 0.85;
const LAND_RESPONSE: f32 = 0.34;
/// Near the tray's top or bottom edge, a drag scrolls the tray by this much a frame.
const EDGE_ZONE: f32 = 36.0;
const SCROLL_STEP: f32 = 10.0;
/// The frame of a free place: how round, and how thick its dashes are.
const FREE_CORNER: f32 = 14.0;
const FREE_LINE: f32 = 1.0;
/// The chosen button's outline stands 6 points outside the key; the scrolling area leaves this room on every side.
const OUTLINE_ROOM: f32 = 8.0;
/// A lifted button may go a third as far past the tray's edge as it is.
const RUBBER: f32 = 3.0;
/// The tray's corners.
const TRAY_CORNER: f32 = 22.0;
/// A button held over the tabs is drawn this small, so that the tab under it shows.
const OVER_TABS: f32 = 0.5;
const UNDER_POINTER: f32 = 12.0;

/// A button being dragged. `at` is its top left in the deck's coordinates and
/// `over` the place it is put in when let go. `target` is the other deck whose
/// tab it is held over.
#[derive(Clone, Debug, PartialEq)]
pub struct Drag {
    pub item: Item,
    pub press: Pos2,
    pub grab: Vec2,
    pub lifted: bool,
    pub at: Vec2,
    pub over: Option<Place>,
    pub target: Option<String>,
}

/// A button that was let go and springs into its place, from `from`.
#[derive(Clone, Debug, PartialEq)]
pub struct Landing {
    pub item: Item,
    pub from: Vec2,
}

/// What the tray's keys and presses did this frame.
#[derive(Default)]
struct Events {
    origin: Pos2,
    clicked: Option<Item>,
    pressed: Option<(Item, Rect)>,
    /// A new button is asked for: the Add place (none), or a free one.
    add: Option<Option<Place>>,
}

/// What a button shows, owned, so that the deck key can borrow it.
pub(super) struct Look {
    pub(super) name: String,
    pub(super) picture: &'static str,
    pub(super) tint: Tint,
    skin: Option<Skin>,
    pub(super) word: String,
    time: String,
    lamp: Option<Lamp>,
    failed: bool,
    /// A switch that is on: a bright face.
    lit: bool,
    /// Half down: on, or running.
    on: bool,
    /// A switch that is off, and whether that is a warning: its picture is
    /// crossed out, and coral for a mute.
    off: Option<bool>,
}

impl Look {
    /// A button at rest with its own picture and colour.
    fn rest(name: String, picture: &'static str, tint: Tint) -> Self {
        Self {
            name,
            picture,
            tint,
            skin: None,
            word: String::new(),
            time: String::new(),
            lamp: None,
            failed: false,
            lit: false,
            on: false,
            off: None,
        }
    }

    /// The picture and colour of a switch that is off, over the button's own.
    fn switched_off(mut self, warns: bool) -> Self {
        self.picture = crossed_out(self.picture, warns);
        if warns {
            self.tint = CORAL;
        }
        self.off = Some(warns);
        self
    }
}

/// How a picture looks while its switch is off: crossed out where there is a
/// picture for that; else, unless it is a mute, in outline.
/// The keys that move the keyboard through the tray: a reveal that holds ends when one is pressed.
const MOVES_KEYS: [Key; 5] = [
    Key::ArrowUp,
    Key::ArrowDown,
    Key::ArrowLeft,
    Key::ArrowRight,
    Key::Tab,
];

/// Whether the reveal of the button added last ends: the person scrolled or pressed in the tray,
/// moved with the keyboard, or chose a button other than the one chosen when it was added.
pub(crate) fn reveal_ends(moved: bool, chosen: Option<&Item>, at_add: Option<&Item>) -> bool {
    moved || (at_add.is_some() && chosen != at_add)
}

fn crossed_out(picture: &'static str, warns: bool) -> &'static str {
    match picture {
        "microphone" => "microphone-slash",
        "video-camera" => "video-camera-slash",
        "bell-slash" => "bell:o",
        "speaker-high" | "speaker-low" => "speaker-slash",
        _ if warns => picture,
        _ => icons::NAMES
            .iter()
            .copied()
            .find(|name| name.strip_suffix(":o") == Some(picture))
            .unwrap_or(picture),
    }
}

/// The id of a key: a stored button by its id, a new one by its number.
pub(super) fn key_id(item: &Item) -> Id {
    let Item::Stored(id) = item;
    Id::NULL.with(("buttons-key", "stored", id.as_str()))
}

/// The tint a stored button's colour shows as.
pub(super) fn tint_of(colour: &str) -> Tint {
    match nearest_colour(colour) {
        "coral" => CORAL,
        "amber" => AMBER,
        "green" => GREEN,
        "cyan" => CYAN_TINT,
        "blue" => BLUE,
        "violet" => VIOLET,
        _ => SLATE,
    }
}

/// The second line of a button that cannot work yet.
const NOT_SET_UP: &str = "Not set up yet";

/// The look of `item` as the deck shows it. The chosen button shows the name,
/// picture and colour of the Edit button form while they are being changed, so a
/// change shows before it is stored.
pub(super) fn look_for(view: &ButtonsView, snap: &Snapshot, item: &Item) -> Look {
    let look = look_of(item, snap);
    match &view.edit.item {
        Some(edited) if edited == item => {
            let form = view.edit.named_form();
            let mut look = shown_as_form(look, &form);
            // What is being set up and cannot work yet says so.
            if look.word.is_empty() && look.time.is_empty() && look.lamp.is_none() {
                let ready = super::edit_save::stored_form(&form);
                if super::edit_save::not_ready_of(view.edit.choice, &ready, &snap.defs_but(item))
                    .is_some()
                {
                    look.word = NOT_SET_UP.to_string();
                }
            }
            look
        }
        _ => look,
    }
}

/// The look with the form's name, picture and colour. A blank name shows as it is stored: "Button".
fn shown_as_form(look: Look, form: &MacroForm) -> Look {
    let name = super::edit_save::stored_form(form).label;
    let off = look.off;
    let look = Look {
        name,
        picture: picture_for(&form.icon, form.site_icon.is_some()),
        tint: tint_of(&form.colour),
        ..look
    };
    match off {
        Some(warns) => look.switched_off(warns),
        None => look,
    }
}

pub(super) fn look_of(item: &Item, snap: &Snapshot) -> Look {
    let Item::Stored(id) = item;
    match snap.definition(id) {
        Some(def) => stored_look(def, snap, id),
        None => new_look(),
    }
}

/// A stored button: its picture and colour, and what is known of its state or,
/// without one, the lamp and second line of its last run.
fn stored_look(def: &MacroDefinition, snap: &Snapshot, id: &str) -> Look {
    let rest = Look::rest(
        def.label.clone(),
        picture_for(&def.icon, def.site_icon.is_some()),
        tint_of(&def.color),
    );
    let told = def.metadata();
    let state = snap.states.iter().find(|state| state.macro_id == id);
    if told.is_switch {
        return switch_look(rest, &told, state, snap, id);
    }
    let program = is_a_program(def);
    match state.map(|state| (state.state(), state)) {
        // A program on its way: its bar moves, and there is no time yet.
        Some((SwitchState::On, state)) if state.opening => opening_look(rest),
        // An open program: a still lamp and since when it is open.
        Some((SwitchState::On, state)) => Look {
            word: "Running".to_string(),
            time: model::elapsed_label(snap.now.saturating_sub(state.since_ms)),
            lamp: Some(Lamp::Open),
            on: true,
            ..rest
        },
        // The program is not open. "Done" says that it was closed, not that a
        // run of the button ended.
        Some((SwitchState::Off, state)) => {
            if let Some(words) = failure(snap, Some(state), id) {
                failed_look(rest, words)
            } else if program && is_pressed(snap, id) {
                opening_look(rest)
            } else if state.closed_at_ms > 0 && snap.now < state.closed_at_ms + model::CLOSED_MS {
                Look {
                    word: "Done".to_string(),
                    lamp: Some(Lamp::Done),
                    ..rest
                }
            } else {
                rest
            }
        }
        // A press that the PC has not answered yet is a program starting; a
        // script is only ever a run, and keeps its moving bar and time.
        _ if program && is_pressed(snap, id) => opening_look(rest),
        _ => run_look(rest, snap, id),
    }
}

/// Whether a button opens a program: the same buttons the host reads the state of.
fn is_a_program(def: &MacroDefinition) -> bool {
    def.kind == MacroKind::Command && deck_host::programs::is_program(&def.command, &def.args)
}

/// Whether the last run of a button is still starting: a press the PC has not
/// answered yet.
fn is_pressed(snap: &Snapshot, id: &str) -> bool {
    matches!(
        model::status(snap.last_run(id), snap.now),
        Status::Running(_)
    )
}

/// A program that is starting: its bar moves, and no time until it is open.
fn opening_look(rest: Look) -> Look {
    Look {
        word: "Opening".to_string(),
        lamp: Some(Lamp::Opening),
        on: true,
        ..rest
    }
}

/// The words of the last run if it failed and nothing newer is known of the
/// button than that failure.
fn failure(snap: &Snapshot, state: Option<&MacroState>, id: &str) -> Option<&'static str> {
    let Status::Failed(words) = model::status(snap.last_run(id), snap.now) else {
        return None;
    };
    let failed_at = snap
        .runs
        .iter()
        .filter(|run| run.macro_id == id)
        .max_by_key(|run| run.started_at_ms)
        .map_or(0, |run| run.finished_at_ms);
    state
        .is_none_or(|state| state.since_ms <= failed_at)
        .then_some(words)
}

/// What a button shows of its last run alone.
fn run_look(rest: Look, snap: &Snapshot, id: &str) -> Look {
    match model::status(snap.last_run(id), snap.now) {
        Status::Ready => rest,
        Status::Running(time) => Look {
            time,
            lamp: Some(Lamp::Running),
            on: true,
            ..rest
        },
        Status::Done => Look {
            word: "Done".to_string(),
            lamp: Some(Lamp::Done),
            ..rest
        },
        Status::Failed(words) => failed_look(rest, words),
    }
}

fn failed_look(rest: Look, words: &str) -> Look {
    Look {
        word: words.to_string(),
        lamp: Some(Lamp::Failed),
        skin: Some(Skin::failed()),
        failed: true,
        ..rest
    }
}

/// A switch: on, off, or not known, which shows the dark lamp and no word. A
/// press that failed shows until something newer is known of the button.
fn switch_look(
    rest: Look,
    told: &Macro,
    state: Option<&MacroState>,
    snap: &Snapshot,
    id: &str,
) -> Look {
    if let Some(words) = failure(snap, state, id) {
        return failed_look(rest, words);
    }
    match state.map(MacroState::state) {
        Some(SwitchState::On) => Look {
            word: told.on_word.clone(),
            lamp: Some(Lamp::On),
            lit: true,
            on: true,
            ..rest
        },
        Some(SwitchState::Off) => Look {
            word: told.off_word.clone(),
            lamp: Some(if told.warn_when_off {
                Lamp::Warned
            } else {
                Lamp::Off
            }),
            ..rest
        }
        .switched_off(told.warn_when_off),
        _ => Look {
            lamp: Some(Lamp::Off),
            ..rest
        },
    }
}

/// A button the file does not hold: "New button", a star, slate, "Not set up yet".
fn new_look() -> Look {
    Look {
        word: NOT_SET_UP.to_string(),
        ..Look::rest("New button".to_string(), "star", SLATE)
    }
}

pub(super) fn deck_key_of(id: Id, look: &Look, width: f32) -> DeckKey<'_> {
    DeckKey {
        id,
        name: &look.name,
        picture: look.picture,
        tint: look.tint,
        skin: look.skin,
        word: &look.word,
        time: &look.time,
        lamp: look.lamp,
        level: None,
        lit: look.lit,
        on: look.on,
        width,
        enabled: true,
        selected: None,
        failed: look.failed,
        held: false,
    }
}

/// A coordinate that is free between 0 and `max` and gives a third of the way past either end.
fn soft(value: f32, max: f32) -> f32 {
    if value < 0.0 {
        value / RUBBER
    } else if value > max {
        max + (value - max) / RUBBER
    } else {
        value
    }
}

/// The line round `rect` with its corners rounded by `radius`, closed: what a
/// dashed border runs along.
pub(super) fn rounded_line(rect: Rect, radius: f32) -> Vec<Pos2> {
    const STEPS: u8 = 8;
    let inner = rect.shrink(radius);
    // The corners clockwise from the top right, each a quarter turn.
    let corners = [
        (inner.right_top(), 3.0),
        (inner.right_bottom(), 0.0),
        (inner.left_bottom(), 1.0),
        (inner.left_top(), 2.0),
    ];
    let mut line: Vec<Pos2> = corners
        .into_iter()
        .flat_map(|(centre, quarter): (Pos2, f32)| {
            (0..=STEPS).map(move |step| {
                let turn =
                    (quarter + f32::from(step) / f32::from(STEPS)) * std::f32::consts::FRAC_PI_2;
                centre + radius * vec2(turn.cos(), turn.sin())
            })
        })
        .collect();
    line.push(line[0]);
    line
}

/// Whether the spring under `id` has come to rest at `to`.
fn landed(ui: &Ui, id: Id, to: f32) -> bool {
    ui.ctx()
        .data(|d| d.get_temp::<Spring>(id))
        .is_some_and(|spring| spring.at_rest(to))
}

impl ButtonsView {
    /// The tiles of the open deck's buttons, as the host's rules take them.
    pub(super) fn tiles_of(snap: &Snapshot, items: &[Item]) -> Vec<Tile> {
        let defs: Option<Vec<&MacroDefinition>> = items
            .iter()
            .map(|Item::Stored(id)| snap.definition(id))
            .collect();
        match defs {
            Some(defs) => tiles::deck_tiles(defs),
            None => items
                .iter()
                .map(|_| Tile {
                    size: Size::new(1, 1),
                    stored: None,
                })
                .collect(),
        }
    }

    /// Writes where the buttons `items` stand in the deck, each with its `sizes`.
    pub(super) fn write_places(
        &self,
        store: &MacroStore,
        items: &[Item],
        sizes: &[Size],
        places: &[Place],
    ) -> Result<(), String> {
        ops::write_places(store, items, sizes, places)
    }

    /// Puts the button `id`, made on the free place `to`, there. The other
    /// buttons of the deck are written where they stand.
    pub(super) fn put_new(
        &self,
        store: &MacroStore,
        snap: &Snapshot,
        page: &str,
        id: &str,
        to: Place,
    ) -> Result<(), String> {
        let items = model::page_items(&snap.stored_pairs(), page);
        let Some(from) = items.iter().position(|Item::Stored(of)| of == id) else {
            return Ok(());
        };
        let cells = Cells::of(&Self::tiles_of(snap, &items));
        let after = tiles::dropped(&cells.sizes, &cells.places, from, to);
        self.write_places(store, &items, &cells.sizes, &after)
    }

    /// The tray with the open page's grid, and what presses and keys do to it.
    pub(crate) fn tray(&mut self, ui: &mut Ui, area: Rect, snap: &Snapshot, store: &MacroStore) {
        ui.painter()
            .rect_filled(area, key::corners(TRAY_CORNER), TRAY);
        let items = self.page_items(snap);
        self.keep_flight_on(&items);
        // A held button that was deleted, or is no longer on the open deck, is let go.
        if self
            .drag
            .as_ref()
            .is_some_and(|drag| !items.contains(&drag.item))
        {
            self.drag = None;
        }

        let mut inner = area.shrink(TRAY_PAD);
        if items.is_empty() {
            ui.painter().text(
                pos2(inner.left(), inner.top()),
                Align2::LEFT_TOP,
                model::EMPTY_LINE,
                fonts::text(15.0),
                SOFT,
            );
            inner.min.y += EMPTY_LINE;
        }
        let tile_list = Self::tiles_of(snap, &items);
        let stored = Cells::of(&tile_list);
        // While a button is held over a place, the others show where they would go.
        let held = self.drag.as_ref().filter(|drag| drag.lifted);
        let shown = match held.and_then(|drag| {
            let from = items.iter().position(|item| *item == drag.item)?;
            Some((from, drag.over?))
        }) {
            Some((from, to)) => {
                let after = tiles::dropped(&stored.sizes, &stored.places, from, to);
                let moved: Vec<Tile> = tile_list
                    .iter()
                    .zip(after)
                    .map(|(tile, place)| Tile {
                        stored: Some(place),
                        ..*tile
                    })
                    .collect();
                Cells::of(&moved)
            }
            None => stored.clone(),
        };
        let width = inner.width();
        let cells: Vec<Cell> = shown
            .places
            .iter()
            .zip(&shown.sizes)
            .map(|(place, size)| places::cell(*place, *size, width))
            .chain(std::iter::once(places::cell(
                shown.add,
                Size::new(1, 1),
                width,
            )))
            .collect();
        let content_h = (shown.rows as f32 * (places::side(width) + model::CELL_GAP)
            - model::CELL_GAP)
            .max(inner.height());
        self.keyboard.cells = stored.clone();

        // The button added last stays in view while the tray changes height (the Undo bar
        // comes and goes), until the person scrolls, presses in the tray or chooses another one.
        let moved = ui.rect_contains_pointer(area)
            && ui.input(|input| {
                input.smooth_scroll_delta.y != 0.0 || input.pointer.primary_pressed()
            })
            || ui.input(|input| MOVES_KEYS.iter().any(|key| input.key_pressed(*key)));
        if reveal_ends(moved, self.chosen.as_ref(), self.reveal_from.as_ref()) {
            self.reveal_to = None;
            self.reveal_from = None;
        }
        if self.reveal_to.is_some() || std::mem::take(&mut self.keyboard.reveal) {
            self.reveal(ui, &items, &cells, &shown, width, inner.height());
        }
        self.settle_landing(ui, &items, &cells);
        let mut events = Events::default();
        self.take_wheel_scroll(ui, area);
        // The viewport is the grid plus OUTLINE_ROOM on every side, so that the outline of a
        // chosen button at the edge is not cut off; the grid itself stays where it is.
        let viewport = inner.expand(OUTLINE_ROOM);
        ui.scope_builder(UiBuilder::new().max_rect(viewport), |ui| {
            let scroll = ScrollArea::vertical()
                .id_salt("buttons-tray")
                .vertical_scroll_offset(self.tray_scroll)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let (content, _) = ui.allocate_exact_size(
                        vec2(
                            inner.width() + 2.0 * OUTLINE_ROOM,
                            content_h + 2.0 * OUTLINE_ROOM,
                        ),
                        Sense::hover(),
                    );
                    let origin = content.min + vec2(OUTLINE_ROOM, OUTLINE_ROOM);
                    events.origin = origin;
                    self.paint_free(ui, origin, width, &shown, &mut events);
                    Self::paint_phone_line(ui, origin, width, &shown);
                    self.paint_deck(ui, origin, snap, &items, &cells, &shown, &mut events);
                });
            self.tray_scroll = scroll.state.clamped_offset().y;
        });

        if let Some(clicked) = events.clicked.take() {
            self.focus_item(ui, &clicked);
            self.chosen = Some(clicked);
            super::way::reach::ask_if_due(ui.ctx());
        }
        if let Some(place) = events.add {
            self.open_way(ui.ctx(), "");
            self.new_place = place;
        }
        self.drag_update(
            ui, inner, content_h, &items, &cells, &stored, &events, snap, store,
        );
    }

    /// The offset that shows the cell at `cell_y` (its place in the grid, `cell_h`
    /// high) completely in the tray's own height `view_h`. The outline of a chosen key
    /// (3 points) then stays inside the tray's margin, which the scroll view keeps.
    pub(crate) fn reveal_offset(offset: f32, cell_y: f32, cell_h: f32, view_h: f32) -> f32 {
        let bottom = cell_y + cell_h;
        if cell_y < offset {
            cell_y
        } else if bottom > offset + view_h {
            bottom - view_h
        } else {
            offset
        }
    }

    /// Scrolls so that the button of the last add (or the one with the keyboard, or
    /// Add, or a free place) is completely in view: before the flight of an added
    /// button is worked out.
    fn reveal(
        &mut self,
        ui: &Ui,
        items: &[Item],
        cells: &[Cell],
        shown: &Cells,
        width: f32,
        height: f32,
    ) {
        let focused = ui.ctx().memory(|m| m.focused());
        let free = shown
            .free()
            .into_iter()
            .find(|place| focused == Some(keyboard::free_id(*place)));
        let added = self
            .reveal_to
            .as_ref()
            .and_then(|item| items.iter().position(|i| i == item));
        let chosen = self.chosen.as_ref();
        let cell = match (added, free) {
            (Some(index), _) => cells[index],
            (None, Some(place)) => places::cell(place, Size::new(1, 1), width),
            (None, None) if focused == Some(keyboard::add_id()) => cells[items.len()],
            (None, None) => match chosen.and_then(|c| items.iter().position(|i| i == c)) {
                Some(index) => cells[index],
                None => return,
            },
        };
        self.tray_scroll = Self::reveal_offset(self.tray_scroll, cell.y, cell.h, height);
    }

    /// The free places: a thin dashed frame with a "+" while the pointer or the
    /// keyboard is on one, and all of them faintly while a button is dragged. A
    /// press on one makes a button there.
    fn paint_free(
        &self,
        ui: &mut Ui,
        origin: Pos2,
        width: f32,
        shown: &Cells,
        events: &mut Events,
    ) {
        let dragging = self.drag.as_ref().is_some_and(|drag| drag.lifted);
        for place in shown.free() {
            let cell = places::cell(place, Size::new(1, 1), width);
            let rect = Rect::from_min_size(origin + vec2(cell.x, cell.y), vec2(cell.w, cell.h));
            let response = ui
                .interact(rect, keyboard::free_id(place), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            key::keep_arrows(ui, &response);
            let name = format!(
                "Free place, row {}, place {}",
                place.row + 1,
                place.column + 1
            );
            response
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name.clone()));
            if response.clicked() {
                events.add = Some(Some(place));
            }
            let keys = response.has_focus() && key::keyboard_in_use(ui);
            if keys {
                key::outline(ui.painter(), rect, 15.0);
            }
            let pointed = !dragging && (response.hovered() || keys);
            if !pointed && !dragging {
                continue;
            }
            let colour = if pointed {
                DASHED
            } else {
                DASHED.gamma_multiply(0.5)
            };
            let painter = ui.painter();
            painter.extend(Shape::dashed_line(
                &rounded_line(rect.shrink(1.0), FREE_CORNER),
                Stroke::new(FREE_LINE, colour),
                6.0,
                5.0,
            ));
            if pointed {
                key::picture(painter, rect.center(), "plus", 22.0, SOFT);
            }
        }
    }

    /// The thin dashed line under the fourth row, with what a phone shows at once.
    /// It lies in the gap between the rows and takes no clicks; it is only there
    /// when something stands in the fifth row or lower.
    fn paint_phone_line(ui: &mut Ui, origin: Pos2, width: f32, shown: &Cells) {
        if !shown.places.iter().any(|at| at.row >= places::PHONE_ROWS) {
            return;
        }
        let y = origin.y + places::phone_line(width);
        let left = origin.x + places::left(width);
        let right = left + places::grid_width(width);
        let painter = ui.painter();
        painter.extend(Shape::dashed_line(
            &[pos2(left, y), pos2(right, y)],
            Stroke::new(1.0, DASHED),
            6.0,
            5.0,
        ));
        painter.text(
            pos2(right, y),
            Align2::RIGHT_CENTER,
            "Your phone shows this much at once",
            fonts::text(11.0),
            SOFT,
        );
    }

    /// Once a let-go button's spring has arrived, it is an ordinary key again.
    fn settle_landing(&mut self, ui: &mut Ui, display: &[Item], cells: &[Cell]) {
        let Some(landing) = self.landing.clone() else {
            return;
        };
        let Some(index) = display.iter().position(|i| *i == landing.item) else {
            self.landing = None;
            return;
        };
        let (cell, id) = (cells[index], key_id(&landing.item));
        if landed(ui, id.with("land-x"), cell.x) && landed(ui, id.with("land-y"), cell.y) {
            ui.ctx().data_mut(|d| {
                d.insert_temp(id.with("x"), Tween::at(cell.x));
                d.insert_temp(id.with("y"), Tween::at(cell.y));
            });
            self.landing = None;
        }
    }

    /// Paints the keys in their places and the Add place last; the lifted key last of all.
    #[allow(clippy::too_many_arguments)]
    fn paint_deck(
        &mut self,
        ui: &mut Ui,
        origin: Pos2,
        snap: &Snapshot,
        display: &[Item],
        cells: &[Cell],
        shown: &Cells,
        events: &mut Events,
    ) {
        let mut lifted: Option<(Item, Rect)> = None;
        let elsewhere = self.frame_is_elsewhere(ui);
        for (item, cell) in display.iter().zip(cells) {
            let rect = self.key_rect(ui, item, *cell, origin);
            if self
                .drag
                .as_ref()
                .is_some_and(|d| d.lifted && d.item == *item)
            {
                lifted = Some((item.clone(), rect));
                continue;
            }
            if let Some(def) = deck_media::media_of(item, snap) {
                let chosen = !elsewhere && self.chosen.as_ref() == Some(item);
                let out = deck_media::paint(ui, rect, item, def, chosen);
                if out.clicked {
                    events.clicked = Some(item.clone());
                }
                if out.pressed && self.drag.is_none() {
                    events.pressed = Some((item.clone(), rect));
                }
                continue;
            }
            if let Some((def, kind)) = deck_controls::control_of(item, snap) {
                let chosen = !elsewhere && self.chosen.as_ref() == Some(item);
                let out = self.paint_control(ui, rect, item, def, kind, chosen, false);
                if out.clicked {
                    events.clicked = Some(item.clone());
                }
                if out.pressed && self.drag.is_none() {
                    events.pressed = Some((item.clone(), rect));
                }
                continue;
            }
            let look = look_for(self, snap, item);
            // A button in flight is not drawn in its place until it lands, where it is pressed.
            let now = ui.input(|input| input.time);
            let (hidden, landing) = self.flight_state(item, rect, now);
            // Nor is its chosen ring: the ring is painted on the layer, which the hidden key does not stop.
            let options = DeckOptions {
                chosen: !elsewhere && !hidden && self.chosen.as_ref() == Some(item),
                draggable: true,
                lift: false,
                height: Some(cell.h),
                ..DeckOptions::default()
            };
            let mut dk = deck_key_of(key_id(item), &look, cell.w);
            dk.held = landing;
            let builder = UiBuilder::new().max_rect(rect);
            let builder = if hidden { builder.invisible() } else { builder };
            let hit = ui
                .scope_builder(builder, |ui| key::deck_key_with(ui, &dk, options))
                .inner;
            key::keep_arrows(ui, &hit.response);
            if hit.response.clicked() {
                events.clicked = Some(item.clone());
            }
            let pressed = ui.input(|i| i.pointer.primary_pressed());
            if self.drag.is_none() && hit.response.hovered() && pressed {
                events.pressed = Some((item.clone(), rect));
            }
        }
        // While a button is dragged over the Add place, that place is taken.
        if shown.thing_at(shown.add).is_none() {
            self.paint_add(ui, origin, cells[display.len()], events);
        }
        if let Some((item, rect)) = lifted {
            // Where it lands when let go is marked clearly.
            if let Some(index) = display.iter().position(|i| *i == item)
                && self.drag.as_ref().is_some_and(|drag| drag.over.is_some())
            {
                let cell = cells[index];
                let at = Rect::from_min_size(origin + vec2(cell.x, cell.y), vec2(cell.w, cell.h));
                ui.painter()
                    .rect_filled(at, key::corners(16.0), SOFT.gamma_multiply(0.18));
                key::outline(ui.painter(), at, 15.0);
            }
            let look = look_for(self, snap, &item);
            let control = deck_controls::control_of(&item, snap);
            let media = deck_media::media_of(&item, snap);
            self.paint_lifted(ui, &item, &look, rect, control, media);
        }
    }

    /// Where a key is painted: under the pointer while lifted, on its spring while it
    /// lands, otherwise on its cell, easing there after the others when the order changes.
    fn key_rect(&self, ui: &mut Ui, item: &Item, cell: Cell, origin: Pos2) -> Rect {
        let id = key_id(item);
        let size = vec2(cell.w, cell.h);
        if let Some(drag) = self.drag.as_ref().filter(|d| d.lifted && d.item == *item) {
            return Rect::from_min_size(origin + drag.at, size);
        }
        if self.landing.as_ref().is_some_and(|l| l.item == *item) {
            let x = motion::spring(ui, id.with("land-x"), cell.x, LAND_DAMPING, LAND_RESPONSE);
            let y = motion::spring(ui, id.with("land-y"), cell.y, LAND_DAMPING, LAND_RESPONSE);
            return Rect::from_min_size(origin + vec2(x, y), size);
        }
        let x = motion::tween(ui, id.with("x"), cell.x, |_| (SHIFT_SECS, EASE));
        let y = motion::tween(ui, id.with("y"), cell.y, |_| (SHIFT_SECS, EASE));
        Rect::from_min_size(origin + vec2(x, y), size)
    }

    /// The lifted button: a shadow under it, and the key 4% larger. It is drawn
    /// over everything, so that it can be taken up to the tabs. Over another
    /// deck's tab it is small and hangs under the pointer, so that the tab's name
    /// can be read.
    fn paint_lifted(
        &self,
        ui: &mut Ui,
        item: &Item,
        look: &Look,
        rect: Rect,
        control: Option<(&MacroDefinition, Kind)>,
        media: Option<&MacroDefinition>,
    ) {
        let layer = LayerId::new(Order::Foreground, Id::NULL.with("deck-lifted"));
        let small = self
            .drag
            .as_ref()
            .filter(|drag| drag.target.is_some())
            .map(|drag| drag.grab.y);
        let pointer = ui.input(|i| i.pointer.latest_pos());
        ui.scope_builder(UiBuilder::new().layer_id(layer).max_rect(rect), |ui| {
            ui.set_clip_rect(ui.ctx().content_rect());
            let transform = match (pointer, small) {
                (Some(at), Some(grab)) => {
                    let under = vec2(0.0, grab * OVER_TABS + UNDER_POINTER);
                    TSTransform::new(at.to_vec2() * (1.0 - OVER_TABS) + under, OVER_TABS)
                }
                _ => TSTransform::IDENTITY,
            };
            ui.with_visual_transform(transform, |ui| {
                let shadow = rect.translate(vec2(0.0, 6.0));
                ui.painter().rect_filled(
                    shadow,
                    key::corners(16.0),
                    Color32::from_black_alpha(110),
                );
                match control {
                    // A control is lifted as a button is: its panel, drawn as the PC has it.
                    Some((def, kind)) => {
                        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                            self.paint_control_lifted(ui, rect, def, kind)
                        });
                    }
                    // A music or AI limits tile is lifted as it is drawn, without a press.
                    None if media.is_some() => {
                        if let Some(def) = media {
                            deck_media::face(ui.painter(), rect, def, true);
                        }
                    }
                    None => {
                        let dk = deck_key_of(key_id(item), look, rect.width());
                        let options = DeckOptions {
                            chosen: true,
                            draggable: true,
                            lift: true,
                            height: Some(rect.height()),
                            ..DeckOptions::default()
                        };
                        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                            key::deck_key_with(ui, &dk, options)
                        });
                    }
                }
            });
        });
    }

    /// The dashed place at the end of the grid; a click adds a new button.
    fn paint_add(&self, ui: &mut Ui, origin: Pos2, cell: Cell, events: &mut Events) {
        let rect = Rect::from_min_size(origin + vec2(cell.x, cell.y), vec2(cell.w, cell.h));
        let response = ui
            .interact(rect, keyboard::add_id(), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        key::keep_arrows(ui, &response);
        if response.clicked() {
            events.add = Some(None);
        }
        if response.has_focus() && key::keyboard_in_use(ui) {
            key::outline(ui.painter(), rect, 15.0);
        }
        let painter = ui.painter();
        // A 2 point dashed border inside the place, as round as a button's corners.
        painter.extend(Shape::dashed_line(
            &rounded_line(rect.shrink(1.0), 14.0),
            Stroke::new(2.0, DASHED),
            6.0,
            5.0,
        ));
        let centre = rect.center();
        key::picture(painter, pos2(centre.x, centre.y - 12.0), "plus", 22.0, SOFT);
        painter.text(
            pos2(centre.x, centre.y + 20.0),
            Align2::CENTER_CENTER,
            "Add",
            fonts::medium(15.0),
            SOFT,
        );
    }

    /// Starts a drag when a button is pressed, moves it while the pointer is down,
    /// and lets it go (one write) or puts it back (Esc).
    #[allow(clippy::too_many_arguments)]
    fn drag_update(
        &mut self,
        ui: &mut Ui,
        inner: Rect,
        content_h: f32,
        items: &[Item],
        cells: &[Cell],
        stored: &Cells,
        events: &Events,
        snap: &Snapshot,
        store: &MacroStore,
    ) {
        if let Some((item, rect)) = events.pressed.clone() {
            let press = ui
                .input(|i| i.pointer.press_origin())
                .unwrap_or_else(|| rect.center());
            self.drag = Some(Drag {
                item,
                press,
                grab: press - rect.min,
                lifted: false,
                at: rect.min - events.origin,
                over: None,
                target: None,
            });
        }
        let Some(mut drag) = self.drag.take() else {
            return;
        };
        let (pointer, down, escape) = ui.input(|i| {
            (
                i.pointer.latest_pos(),
                i.pointer.primary_down(),
                i.key_pressed(Key::Escape),
            )
        });
        if down && !escape {
            if let Some(p) = pointer {
                if !drag.lifted && (p - drag.press).length() >= DRAG_START {
                    drag.lifted = true;
                    self.chosen = Some(drag.item.clone());
                }
                if drag.lifted {
                    let Some(from) = items.iter().position(|i| *i == drag.item) else {
                        return;
                    };
                    let cell = cells[from];
                    let max = vec2(
                        (inner.width() - cell.w).max(0.0),
                        (content_h - cell.h).max(0.0),
                    );
                    let local = p - events.origin.to_vec2();
                    // Above the tray it goes freely, up to the tabs.
                    let above = p.y < inner.top() - TRAY_PAD;
                    let free = local.y - drag.grab.y;
                    drag.at = vec2(
                        soft(local.x - drag.grab.x, max.x),
                        if above { free } else { soft(free, max.y) },
                    );
                    drag.target = self
                        .tabs
                        .under(p)
                        .filter(|deck| self.open.as_deref() != Some(*deck))
                        .map(str::to_string);
                    let over_tabs = self.tabs.slot().is_some_and(|slot| slot.contains(p));
                    drag.over = (!over_tabs && !above).then(|| {
                        // The middle of the first place it takes says where it goes.
                        let half = places::side(inner.width()) / 2.0;
                        let under =
                            places::place_under(drag.at.x + half, drag.at.y + half, inner.width());
                        tiles::landing(under, stored.sizes[from])
                    });
                    if p.y < inner.top() + EDGE_ZONE && !above {
                        self.tray_scroll = (self.tray_scroll - SCROLL_STEP).max(0.0);
                    } else if p.y > inner.bottom() - EDGE_ZONE {
                        self.tray_scroll += SCROLL_STEP;
                    }
                    ui.ctx().request_repaint();
                }
            }
            self.drag = Some(drag);
            return;
        }
        // A drag over the tabs may have scrolled the open deck out of view.
        if drag.lifted {
            self.tabs.show_open();
        }
        // Let go over another deck's tab: the button goes to that deck.
        if drag.lifted
            && !escape
            && let Some(deck) = drag.target.clone()
        {
            self.move_button(store, snap, &drag.item, &deck);
            return;
        }
        // Let go, or Esc: a lifted button springs from where it is to its place.
        if drag.lifted {
            let now = ui.input(|i| i.time);
            let id = key_id(&drag.item);
            let from = drag.at;
            ui.ctx().data_mut(|d| {
                d.insert_temp(id.with("land-x"), Spring::resting(from.x, now));
                d.insert_temp(id.with("land-y"), Spring::resting(from.y, now));
            });
            self.landing = Some(Landing {
                item: drag.item.clone(),
                from,
            });
            if let Some(from) = items.iter().position(|i| *i == drag.item)
                && let Some(to) = drag.over.filter(|to| !escape && *to != stored.places[from])
            {
                let after = tiles::dropped(&stored.sizes, &stored.places, from, to);
                if let Err(error) = self.write_places(store, items, &stored.sizes, &after) {
                    self.notice(format!("Could not save that. {error}"), snap.clock);
                }
            }
        }
    }

    /// Gives the keyboard to a key, so that the next arrow goes from it.
    fn focus_item(&self, ui: &Ui, item: &Item) {
        ui.ctx().memory_mut(|m| m.request_focus(key_id(item)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The offset the tray scrolls to shows a cell completely inside the tray's own
    /// area (its height, without the margin that the outline needs): a cell below the
    /// view ends at its bottom, one above it starts at its top, and a cell in the
    /// view does not move the view.
    #[test]
    fn a_cell_is_shown_completely_and_the_view_moves_no_further_than_it_must() {
        let view = 300.0;
        let cell_h = 92.0;
        assert_eq!(
            ButtonsView::reveal_offset(0.0, 500.0, cell_h, view),
            592.0 - view,
            "below"
        );
        assert_eq!(
            ButtonsView::reveal_offset(100.0, 1000.0, cell_h, view),
            1092.0 - view,
            "far below"
        );
        assert_eq!(
            ButtonsView::reveal_offset(400.0, 0.0, cell_h, view),
            0.0,
            "above"
        );
        assert_eq!(
            ButtonsView::reveal_offset(120.0, 200.0, cell_h, view),
            120.0,
            "in view"
        );
    }

    /// The reveal of the button added last holds until the person scrolls, moves with the
    /// keyboard, or chooses another button; nothing else ends it (a tray that changes height does not).
    #[test]
    fn a_reveal_ends_only_when_the_person_moves_or_chooses_another_button() {
        let first = Item::Stored("first".into());
        let second = Item::Stored("second".into());
        assert!(
            !reveal_ends(false, Some(&first), Some(&first)),
            "nothing happened"
        );
        assert!(
            reveal_ends(true, Some(&first), Some(&first)),
            "scrolled, pressed or moved"
        );
        assert!(
            reveal_ends(false, Some(&second), Some(&first)),
            "another button is chosen"
        );
        assert!(
            !reveal_ends(false, Some(&first), None),
            "no add to hold for"
        );
    }

    #[test]
    fn the_dashed_place_has_round_corners_and_stays_in_its_place() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(100.0, 90.0));
        let line = rounded_line(rect, 15.0);
        assert_eq!(line.first(), line.last(), "closed");
        for point in &line {
            assert!(rect.expand(0.01).contains(*point), "{point:?}");
            // No point of the line comes into a corner of the square.
            for corner in [
                rect.left_top(),
                rect.right_top(),
                rect.left_bottom(),
                rect.right_bottom(),
            ] {
                assert!(point.distance(corner) > 6.0, "{point:?} at {corner:?}");
            }
        }
        for side in [rect.top(), rect.bottom()] {
            assert!(line.iter().any(|p| (p.y - side).abs() < 0.01));
        }
    }
}

#[cfg(test)]
mod state_tests {
    use super::*;
    use deck_host::macros::MacroRegistry;
    use deck_protocol::{MacroRun, MacroRunState, MacroState, SwitchState};

    const BUTTONS: &str = "[[macros]]\nid = \"mic\"\nlabel = \"Mic\"\nkind = \"mic\"\nicon = \":microphone\"\n\n\
        [[macros]]\nid = \"app\"\nlabel = \"App\"\ncommand = \"app\"\nicon = \":globe\"\n";
    const NOW: u64 = 1_000_000;

    fn snap(
        state: Option<(&str, SwitchState, u64, u64)>,
        run: Option<(&str, MacroRunState, u64)>,
    ) -> Snapshot {
        Snapshot {
            defs: MacroRegistry::from_toml(BUTTONS)
                .expect("buttons")
                .macros()
                .to_vec(),
            states: state
                .map(|(id, state, since_ms, closed_at_ms)| MacroState {
                    macro_id: id.to_string(),
                    state: state as i32,
                    since_ms,
                    closed_at_ms,
                    opening: false,
                    value: None,
                    chosen: None,
                    gone: Vec::new(),
                })
                .into_iter()
                .collect(),
            runs: run
                .map(|(id, state, at)| MacroRun {
                    macro_id: id.to_string(),
                    state: state as i32,
                    started_at_ms: at,
                    finished_at_ms: at,
                    ..MacroRun::default()
                })
                .into_iter()
                .collect(),
            now: NOW,
            clock: 0.0,
        }
    }

    fn look(snap: &Snapshot, id: &str) -> Look {
        look_of(&Item::Stored(id.to_string()), snap)
    }

    #[test]
    fn a_mic_is_bright_while_on_and_dark_with_a_ring_and_crossed_out_while_muted() {
        let on = look(&snap(Some(("mic", SwitchState::On, 5, 0)), None), "mic");
        assert_eq!(
            (on.word.as_str(), on.lamp, on.lit, on.on),
            ("On", Some(Lamp::On), true, true)
        );
        assert_eq!(on.picture, "microphone");
        let off = look(&snap(Some(("mic", SwitchState::Off, 5, 0)), None), "mic");
        assert_eq!(
            (off.word.as_str(), off.lamp, off.lit, off.on),
            ("Muted", Some(Lamp::Warned), false, false)
        );
        assert_eq!(off.picture, "microphone-slash");
        assert_eq!(off.tint, CORAL);
    }

    #[test]
    fn what_is_not_known_shows_the_dark_lamp_and_no_word() {
        for state in [Some(("mic", SwitchState::Unknown, 5, 0)), None] {
            let unknown = look(&snap(state, None), "mic");
            assert_eq!(
                (unknown.word.as_str(), unknown.lamp, unknown.lit),
                ("", Some(Lamp::Off), false)
            );
        }
    }

    #[test]
    fn a_press_on_a_mic_shows_no_done_and_a_failed_one_only_until_the_state_changes() {
        let done = snap(
            Some(("mic", SwitchState::On, 5, 0)),
            Some(("mic", MacroRunState::Succeeded, NOW - 10)),
        );
        assert_eq!(look(&done, "mic").word, "On");
        let failed = snap(
            Some(("mic", SwitchState::On, 5, 0)),
            Some(("mic", MacroRunState::Failed, NOW - 10)),
        );
        assert!(look(&failed, "mic").failed);
        let changed = snap(
            Some(("mic", SwitchState::Off, NOW - 5, 0)),
            Some(("mic", MacroRunState::Failed, NOW - 10)),
        );
        assert_eq!(look(&changed, "mic").word, "Muted");
    }

    #[test]
    fn an_open_program_says_running_with_its_time_and_done_when_it_was_closed() {
        let running = look(
            &snap(Some(("app", SwitchState::On, NOW - 65_000, 0)), None),
            "app",
        );
        assert_eq!(
            (running.word.as_str(), running.time.as_str()),
            ("Running", "1:05")
        );
        assert_eq!((running.lamp, running.on), (Some(Lamp::Open), true));
        let closed = |ago| {
            look(
                &snap(Some(("app", SwitchState::Off, NOW - ago, NOW - ago)), None),
                "app",
            )
        };
        assert_eq!(
            (closed(2999).word.as_str(), closed(2999).lamp),
            ("Done", Some(Lamp::Done))
        );
        assert_eq!((closed(3000).word.as_str(), closed(3000).lamp), ("", None));
        // A run that ended without the program being seen is not a closed program.
        let handed = snap(
            Some(("app", SwitchState::Off, 5, 0)),
            Some(("app", MacroRunState::Succeeded, NOW - 10)),
        );
        assert_eq!(look(&handed, "app").word, "");
        let broken = snap(
            Some(("app", SwitchState::Off, 5, 0)),
            Some(("app", MacroRunState::Failed, NOW - 10)),
        );
        assert!(look(&broken, "app").failed);
        // A failure from before the program was last open is over.
        let later = snap(
            Some(("app", SwitchState::Off, NOW - 100, NOW - 100)),
            Some(("app", MacroRunState::Failed, NOW - 9000)),
        );
        assert_eq!(
            (
                look(&later, "app").failed,
                look(&later, "app").word.as_str()
            ),
            (false, "Done")
        );
    }
    /// A snapshot where the program's state says it is opening: on, and its window not there yet.
    fn opening_program(since_ms: u64) -> Snapshot {
        let mut snap = snap(Some(("app", SwitchState::On, since_ms, 0)), None);
        snap.states[0].opening = true;
        snap
    }

    #[test]
    fn an_opening_program_says_opening_with_the_moving_lamp_and_no_time() {
        let opening = look(&opening_program(NOW - 3000), "app");
        assert_eq!(
            (opening.word.as_str(), opening.time.as_str()),
            ("Opening", "")
        );
        assert_eq!((opening.lamp, opening.on), (Some(Lamp::Opening), true));
    }

    #[test]
    fn a_program_that_is_no_longer_opening_says_running_with_the_still_lamp() {
        let mut snap = opening_program(NOW - 3000);
        snap.states[0].opening = false;
        let open = look(&snap, "app");
        assert_eq!(
            (open.word.as_str(), open.time.as_str()),
            ("Running", "0:03")
        );
        assert_eq!((open.lamp, open.on), (Some(Lamp::Open), true));
    }

    #[test]
    fn a_press_the_pc_has_not_answered_yet_says_opening_whether_or_not_its_state_is_known() {
        let started = Some(("app", MacroRunState::Running, NOW - 300));
        for state in [None, Some(("app", SwitchState::Off, 5, 0))] {
            let pressed = look(&snap(state, started), "app");
            assert_eq!(
                (pressed.word.as_str(), pressed.time.as_str(), pressed.lamp),
                ("Opening", "", Some(Lamp::Opening))
            );
        }
    }

    #[test]
    fn a_program_closed_while_it_was_opening_says_done_and_is_not_opening() {
        let mut closed = snap(Some(("app", SwitchState::Off, NOW - 100, NOW - 100)), None);
        closed.states[0].opening = true;
        let closed = look(&closed, "app");
        assert_eq!(
            (closed.word.as_str(), closed.lamp),
            ("Done", Some(Lamp::Done))
        );
    }

    #[test]
    fn a_switch_is_never_opening_even_when_the_state_says_so() {
        let mut mic = snap(Some(("mic", SwitchState::On, 5, 0)), None);
        mic.states[0].opening = true;
        let mic = look(&mic, "mic");
        assert_eq!((mic.word.as_str(), mic.lamp), ("On", Some(Lamp::On)));
    }
    #[test]
    fn a_script_that_runs_keeps_its_moving_lamp_and_its_time() {
        let scripts = "[[macros]]\nid = \"backup\"\nlabel = \"Backup\"\nkind = \"script\"\n\
            interpreter = \"sh\"\nscript = \"true\"\nicon = \":folder\"\n";
        let mut running = snap(None, Some(("backup", MacroRunState::Running, NOW - 8000)));
        running.defs = MacroRegistry::from_toml(scripts)
            .expect("scripts")
            .macros()
            .to_vec();
        let run = look(&running, "backup");
        assert_eq!(
            (run.word.as_str(), run.time.as_str(), run.lamp),
            ("", "0:08", Some(Lamp::Running))
        );
    }
}
