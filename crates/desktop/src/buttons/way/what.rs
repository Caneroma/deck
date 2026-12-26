//! "What should your button do?": the first page of the way. A search field
//! over everything, and while it is empty four answers and, under them, a
//! script's.
//! Typing shows what `find` finds; nothing found offers "Is it a website?" and
//! "Is it a file on this PC?". The answers that are not built yet go the old
//! way (`Step::Old`). The list scrolls. Under 900 wide the answers are compact,
//! and a narrow list stands in fewer columns.

use eframe::egui::{Id, Rect, Ui, pos2, vec2};

use super::change;
use super::choose::{self, Taken};
use super::find::{Found, Picture, Scope};
use super::parts::{self, Card, Label, Pic, column_count, row, scrolled};
use super::results::{self, AMBER, BLUE, CYAN, GREEN, SLATE};
use super::sheet::Step;
use super::{Page, Tab, Way};
use crate::buttons::programs::Programs;
use crate::look::colors::{SOFT, TEXT};
use crate::look::fonts;

pub const TITLE: &str = "What should your button do?";
const TITLE_SIZE: f32 = 27.0;
/// The room the X takes at the right of the title.
const TITLE_SIDE: f32 = 60.0;
/// From the title to the search field, and from the field to the list.
const TITLE_GAP: f32 = 16.0;
/// The note under the title of a program's page: 15px.
const NOTE_SIZE: f32 = 15.0;
pub const LIST_GAP: f32 = 20.0;
pub const FIELD_HEIGHT: f32 = 50.0;
const HINT: &str = "Just type it: YouTube, mute, copy ...";
const TILE_HEIGHT: f32 = 60.0;
const TILE_GAP: f32 = 11.0;
const TILE_MIN: f32 = 260.0;
const CARD_HEIGHT: f32 = 104.0;
const COMPACT_HEIGHT: f32 = 84.0;
const CARD_GAP: f32 = 14.0;
const CARD_MIN: f32 = 260.0;
/// The narrower minimum of the compact cards: two of them still fit.
const COMPACT_MIN: f32 = 220.0;
/// The script's answer under them.
const SMALL_HEIGHT: f32 = 72.0;

/// Where an answer of the first page leads: a page of the way, or the old way
/// until its page is built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Go {
    Open,
    Sound,
    Keys,
    Pc,
    Script,
}

impl Go {
    fn step(self) -> Step {
        match self {
            Go::Open => Step::Forward(Page::Open),
            Go::Sound => Step::Forward(Page::Sound),
            Go::Keys => Step::Forward(Page::Keys {
                only: None,
                then: None,
            }),
            Go::Pc => Step::Forward(Page::Pc),
            Go::Script => Step::Forward(Page::Script),
        }
    }
}

/// The answers of the first page: picture, colour, title, the line under it,
/// and the page a press goes to.
const ANSWERS: [(&str, &str, &str, &str, Go); 4] = [
    (
        "rocket-launch",
        CYAN,
        "Open something",
        "A program, a website or a folder",
        Go::Open,
    ),
    (
        "speaker-high",
        GREEN,
        "Sound and mic",
        "Mute, volume, music, speakers",
        Go::Sound,
    ),
    (
        "keyboard",
        BLUE,
        "Press keys for me",
        "Any shortcut, like Ctrl + C",
        Go::Keys,
    ),
    (
        "desktop",
        AMBER,
        "Control this PC",
        "Lock, sleep, brightness",
        Go::Pc,
    ),
];
/// The answer under the four, as wide as both columns.
const SCRIPT: (&str, &str, &str, &str, Go) = (
    "file-code",
    SLATE,
    "Run a script",
    "If you write your own",
    Go::Script,
);

/// Draws the title of a page and its search field, and returns the list under
/// them. The title wraps before the X. With `one_program`, the note that a program
/// may not work in every program stands under the title. `enter` is whether Enter
/// was pressed in the field this frame.
pub fn top(
    ui: &mut Ui,
    ask: Rect,
    title: &str,
    way: &mut Way,
    hint: &str,
    one_program: bool,
) -> Rect {
    let painter = ui.painter().clone();
    let galley = painter.layout(
        title.to_owned(),
        fonts::medium(TITLE_SIZE),
        TEXT,
        ask.width() - TITLE_SIDE,
    );
    let title_height = galley.size().y;
    painter.galley(ask.left_top(), galley, TEXT);
    let mut field_top = ask.top() + title_height + TITLE_GAP;
    if one_program {
        let note = parts::experimental_galley(&painter, ask.width(), NOTE_SIZE);
        let note_top = field_top;
        field_top += note.size().y + TITLE_GAP;
        painter.galley(pos2(ask.left(), note_top), note, SOFT);
    }
    let field_id = Id::NULL.with("way-search");
    let field_at =
        Rect::from_min_size(pos2(ask.left(), field_top), vec2(ask.width(), FIELD_HEIGHT));
    if parts::search(ui, field_at, &mut way.field, field_id, hint) {
        way.field.at = 0;
    }
    // A change of a website opens with its address selected, so that the first typing replaces it.
    if std::mem::take(&mut way.select_field) {
        select_all(ui.ctx(), field_id, way.field.query.chars().count());
    }
    Rect::from_min_max(pos2(ask.left(), field_at.bottom() + LIST_GAP), ask.max)
}

/// Selects the whole text of the field `id`, when the field has been drawn.
fn select_all(ctx: &eframe::egui::Context, id: Id, chars: usize) {
    use eframe::egui::TextEdit;
    use eframe::egui::text::{CCursor, CCursorRange};
    if let Some(mut state) = TextEdit::load_state(ctx, id) {
        state.cursor.set_char_range(Some(CCursorRange::two(
            CCursor::new(0),
            CCursor::new(chars),
        )));
        state.store(ctx, id);
    }
}

/// Shows the page in `ask`, the right of the sheet inside its padding. Returns
/// what a press on it means. `compact` is the narrow window's size of cards.
pub fn show(
    ui: &mut Ui,
    ask: Rect,
    way: &mut Way,
    programs: &mut Programs,
    compact: bool,
    enter: bool,
) -> Step {
    let list = top(ui, ask, TITLE, way, HINT, false);
    if way.field.query.trim().is_empty() {
        cards(ui, list, compact)
    } else {
        results(ui, list, way, programs, enter, Scope::Everything)
    }
}

/// The four answers, and under them the script's.
fn cards(ui: &mut Ui, list: Rect, compact: bool) -> Step {
    let min = if compact { COMPACT_MIN } else { CARD_MIN };
    let columns = column_count(list.width(), 2, min, CARD_GAP);
    let (height, kind) = if compact {
        (COMPACT_HEIGHT, Card::Compact)
    } else {
        (CARD_HEIGHT, Card::Big)
    };
    scrolled(ui, list, |ui| {
        let mut step = Step::Stay;
        for (line, answers) in ANSWERS.chunks(columns).enumerate() {
            let cells = row(ui, columns, height, CARD_GAP);
            for (index, (cell, answer)) in cells.into_iter().zip(answers).enumerate() {
                let id = Id::NULL.with(("way-card", line * columns + index));
                if card(ui, cell, id, answer, kind) {
                    step = answer.4.step();
                }
            }
            ui.add_space(CARD_GAP);
        }
        let cells = row(ui, 1, SMALL_HEIGHT, CARD_GAP);
        let id = Id::NULL.with(("way-card", ANSWERS.len()));
        if card(ui, cells[0], id, &SCRIPT, Card::Small) {
            step = SCRIPT.4.step();
        }
        step
    })
}

/// One answer of the first page as a card. True when it is pressed.
fn card(
    ui: &mut Ui,
    at: Rect,
    id: Id,
    answer: &(&'static str, &str, &str, &str, Go),
    kind: Card,
) -> bool {
    let (picture, colour, title, line, _) = answer;
    let words = Label {
        title,
        line: Some(line),
        key: None,
    };
    parts::card(ui, at, id, picture, colour, &words, kind)
}

/// The id of result `index` of a search, as its tile is drawn.
pub(super) fn result_id(index: usize) -> Id {
    Id::NULL.with(("way-found", index))
}

/// What the search found, as tiles. The one Enter takes has the blue frame and
/// "Enter": the first, or the one the keyboard is on. Nothing found offers two
/// more tiles.
pub(super) fn results(
    ui: &mut Ui,
    list: Rect,
    way: &mut Way,
    programs: &mut Programs,
    enter: bool,
    scope: Scope,
) -> Step {
    let query = way.field.query.clone();
    let shown: Vec<Found> = way
        .results
        .found(
            &query,
            programs.list(),
            programs.version(),
            scope,
            super::reach::now(),
        )
        .to_vec();
    if shown.is_empty() {
        return nothing_found(ui, list, way);
    }
    let count = shown.len();
    let columns = column_count(list.width(), 2, TILE_MIN, TILE_GAP);
    let focused = (0..count).find(|index| {
        ui.ctx()
            .memory(|memory| memory.has_focus(result_id(*index)))
    });
    if let Some(index) = focused {
        way.field.at = index;
    }
    let at = way.field.at.min(count - 1);
    let mut step = Step::Stay;
    let here = way.here.clone();
    if enter {
        way.inside.clone_from(&shown[at].inside);
        step = take_at(&shown[at], here.as_deref());
    }
    let mut inside = None;
    let painter = ui.painter().clone();
    let width = (list.width() - TILE_GAP * (columns as f32 - 1.0)) / columns as f32;
    let now = way.change.as_ref();
    let labels: Vec<Label> = shown
        .iter()
        .enumerate()
        .map(|(index, found)| Label {
            title: &found.title,
            line: Some(line_of(found, here.as_deref())),
            key: if index == at {
                Some("Enter")
            } else {
                now.and_then(|change| change::now_of(found, Some(change)).then_some("Now"))
            },
        })
        .collect();
    let picked = scrolled(ui, list, |ui| {
        let mut step = Step::Stay;
        for (line, found_line) in shown.chunks(columns).enumerate() {
            let line_height = labels[line * columns..]
                .iter()
                .take(columns)
                .map(|label| parts::tile_height(&painter, label, width))
                .fold(TILE_HEIGHT, f32::max);
            let cells = row(ui, columns, line_height, TILE_GAP);
            for (column, (cell, found)) in cells.into_iter().zip(found_line).enumerate() {
                let index = line * columns + column;
                let pic = match found.picture {
                    Picture::Symbol(name) => Pic::Symbol(name),
                    Picture::Program(program) => {
                        let name = programs.list()[program].name.clone();
                        let path = programs.list()[program].icon.clone();
                        let icon = match (path, ui.is_rect_visible(cell)) {
                            (Some(path), true) => programs.icon(ui.ctx(), &path).cloned(),
                            _ => None,
                        };
                        Pic::Program { name, icon }
                    }
                };
                let ring = (index == at).then_some(parts::ENTER_RING);
                if parts::tile(
                    ui,
                    cell,
                    result_id(index),
                    &labels[index],
                    pic,
                    found.colour,
                    ring,
                ) {
                    inside = Some(found.inside.clone());
                    step = take_at(found, here.as_deref());
                }
            }
            ui.add_space(TILE_GAP);
        }
        step
    });
    if let Some(inside) = inside {
        way.inside = inside;
    }
    if picked != Step::Stay {
        step = picked;
    }
    step
}

/// The step of taking a result: a button the way makes, or a page of the way.
pub(super) fn take(found: &Found) -> Step {
    match choose::took(found.clone()) {
        Taken::Here(choice, form) => Step::Take(choice, form),
        Taken::Page(page) => Step::Forward(page),
    }
}

/// The step of taking a result while the open deck has the Music tile `here`:
/// "Music on your deck" then leads to that tile instead of making another.
pub(super) fn take_at(found: &Found, here: Option<&str>) -> Step {
    match here {
        Some(id) if found.title == results::MUSIC_TITLE => Step::Show(id.to_string()),
        _ => take(found),
    }
}

/// The line a result shows: "Already on this deck" for the Music tile when the open
/// deck has one.
fn line_of<'a>(found: &'a Found, here: Option<&str>) -> &'a str {
    match here {
        Some(_) if found.title == results::MUSIC_TITLE => results::ALREADY_LINE,
        _ => &found.line,
    }
}

/// Nothing is called the query: two ways that are not in the search. "Is it a
/// website?" takes the query as an address; "Is it a file on this PC?" leads to
/// the folders of "What should it open?", or shows them when that page is shown.
fn nothing_found(ui: &mut Ui, list: Rect, way: &mut Way) -> Step {
    let query = way.field.query.trim().to_string();
    let shown = format!("Nothing here is called \"{query}\".");
    let painter = ui.painter().clone();
    let height = parts::quiet(&painter, list.left_top(), &shown, list.width());
    let top = list.top() + height + 16.0;
    let list = Rect::from_min_max(pos2(list.left(), top), list.max);
    let columns = column_count(list.width(), 2, TILE_MIN, TILE_GAP);
    let guess = choose::guess_address(&query);
    let website = Label {
        title: "Is it a website?",
        line: Some(&format!("Type the whole address, like {guess}")),
        key: None,
    };
    let file = Label {
        title: "Is it a file on this PC?",
        line: Some("Find it yourself"),
        key: None,
    };
    let width = (list.width() - TILE_GAP * (columns as f32 - 1.0)) / columns as f32;
    let mut step = Step::Stay;
    scrolled(ui, list, |ui| {
        let tiles = [
            (&website, "globe", BLUE, "way-website"),
            (&file, "folder", AMBER, "way-file"),
        ];
        for tile_line in tiles.chunks(columns) {
            let line_height = tile_line
                .iter()
                .map(|(label, ..)| parts::tile_height(&painter, label, width))
                .fold(TILE_HEIGHT, f32::max);
            let cells = row(ui, columns, line_height, TILE_GAP);
            for ((label, picture, colour, id), cell) in tile_line.iter().zip(cells) {
                if parts::tile(
                    ui,
                    cell,
                    Id::NULL.with(*id),
                    label,
                    Pic::Symbol(picture),
                    colour,
                    None,
                ) {
                    if *id == "way-website" {
                        way.field.query = guess.clone();
                        way.field.at = 0;
                    } else {
                        way.tab = Tab::Folders;
                        way.field.query.clear();
                        way.field.at = 0;
                        if way.page() != &Page::Open {
                            step = Step::Forward(Page::Open);
                        }
                    }
                }
            }
            ui.add_space(TILE_GAP);
        }
        Step::Stay
    });
    step
}
