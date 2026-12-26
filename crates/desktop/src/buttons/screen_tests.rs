//! The harness of the tests of "Your Decks" and of "New button": a window
//! 1200 x 760 drawn frame by frame without a screen, with the pointer and with
//! the keyboard, against a real store in a temporary folder. The programs are
//! invented.

use std::path::PathBuf;

use deck_host::macros::{MacroRegistry, MacroService, MacroSettings, MacroStore};
use deck_host::programs::Program;
use eframe::egui::{
    self, Event, Key, Modifiers, PointerButton, Pos2, Rect, Shape, Stroke, pos2, vec2,
};

use super::ButtonsView;
use super::files::Files;
use super::model::Item;
use super::programs::Programs;
use crate::host::MacroHandles;
use crate::look::colors::TEXT;

/// Right of this is the column of a 1200 wide window.
pub(super) const COLUMN: f32 = 800.0;
/// The sentence under the title of "Your Decks", as the section draws it.
pub(super) const LINE: &str = "Click a button to change it.";

/// The programs of an invented PC: the list is never read from this one.
pub(super) fn programs() -> Programs {
    let program = |name: &str, command: &str, args: &[&str], category: &str| Program {
        name: name.into(),
        command: command.into(),
        args: args.iter().map(|a| a.to_string()).collect(),
        categories: vec![category.to_string()],
        ..Program::default()
    };
    Programs::fixed(
        vec![
            program("Browser", "surf", &["--new-window"], "WebBrowser"),
            program("Calculator", "calc", &[], "Calculator"),
            program("Music player", "player", &[], "Audio"),
        ],
        vec![2],
    )
}

/// A view whose programs are invented and which has no file window.
pub(super) fn view() -> ButtonsView {
    let mut view = ButtonsView::new();
    view.programs = programs();
    view.files = Files::answering(None);
    view
}

/// A window 1200 x 760 with the section inside the page's margins, as the app draws it.
pub(super) struct Screen {
    pub(super) ctx: egui::Context,
    pub(super) view: ButtonsView,
    pub(super) handles: MacroHandles,
    pub(super) time: f64,
    /// How many frames `settle` lets pass.
    pub(super) patience: usize,
    /// The size of the window.
    pub(super) size: egui::Vec2,
    /// Where runs are started, when a test starts one.
    pub(super) runtime: Option<tokio::runtime::Handle>,
    /// What the last frame painted, with where, and how many white frames.
    pub(super) words: Vec<(String, Rect)>,
    /// The names and roles the last frame gave the screen reader, as the accessibility tree has them.
    pub(super) names: Vec<(String, egui::Role)>,
    /// The same names with where each widget is, as the accessibility tree has them.
    pub(super) boxes: Vec<(String, egui::Role, Rect)>,
    pub(super) outlines: Vec<Rect>,
    pub(super) path: PathBuf,
    pub(super) _dir: tempfile::TempDir,
}

impl Screen {
    /// Buttons as (id, deck); each button's name is its id.
    pub(super) fn with(buttons: &[(&str, &str)]) -> Self {
        let mut text = String::new();
        for (id, group) in buttons {
            text.push_str(&format!(
                "[[macros]]\nid = \"{id}\"\nlabel = \"{id}\"\ngroup = \"{group}\"\ncommand = \"prog\"\n\n"
            ));
        }
        Self::with_text(&text)
    }

    /// The window over a file of buttons as it is written (`macros.toml`).
    pub(super) fn with_text(text: &str) -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("macros.toml");
        std::fs::write(&path, text).expect("written");
        let registry = MacroRegistry::from_toml(text).expect("valid buttons");
        let service = MacroService::new(registry, MacroSettings::default());
        let handles = MacroHandles {
            store: std::sync::Arc::new(MacroStore::new(path.clone(), service.clone())),
            service,
        };
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        crate::theme::install(&ctx);
        let mut screen = Self {
            ctx,
            view: view(),
            handles,
            time: 1.0,
            patience: 45,
            size: vec2(1200.0, 760.0),
            runtime: None,
            words: Vec::new(),
            names: Vec::new(),
            boxes: Vec::new(),
            outlines: Vec::new(),
            path,
            _dir: dir,
        };
        screen.settle();
        screen
    }

    pub(super) fn frame(&mut self, events: Vec<Event>) {
        self.time += 1.0 / 30.0;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let (view, handles) = (&mut self.view, &self.handles);
        let runtime = self.runtime.as_ref();
        let corner = pos2(self.size.x - 28.0, self.size.y - 24.0);
        let mut output = self.ctx.run_ui(input, |ui| {
            let page = Rect::from_min_max(pos2(240.0, 24.0), corner);
            ui.scope_builder(egui::UiBuilder::new().max_rect(page), |ui| {
                view.show(ui, handles, runtime, "Your Decks", LINE);
            });
        });
        self.names.clear();
        self.boxes.clear();
        if let Some(update) = output.platform_output.accesskit_update.take() {
            for (_, node) in update.nodes {
                if let Some(label) = node.label() {
                    self.names.push((label.to_string(), node.role()));
                    if let Some(at) = node.bounds() {
                        let at = Rect::from_min_max(
                            pos2(at.x0 as f32, at.y0 as f32),
                            pos2(at.x1 as f32, at.y1 as f32),
                        );
                        self.boxes.push((label.to_string(), node.role(), at));
                    }
                }
            }
        }
        output.textures_delta.clear();
        self.words.clear();
        self.outlines.clear();
        for clipped in output.shapes {
            collect(&clipped.shape, clipped.clip_rect, &mut self.words);
            if let Shape::Rect(rect) = &clipped.shape
                && rect.stroke == Stroke::new(3.0, TEXT)
                && (rect.rect.left() < COLUMN || self.view.window.is_some())
            {
                self.outlines.push(rect.rect);
            }
        }
    }

    /// Frames until what moves has come to rest.
    pub(super) fn settle(&mut self) {
        for _ in 0..self.patience {
            self.frame(Vec::new());
        }
    }

    /// Where `text` is painted: in the deck before the column, the first from the top.
    pub(super) fn at(&self, text: &str) -> Pos2 {
        self.find(text)
            .unwrap_or_else(|| panic!("{text:?} is not shown: {:?}", self.shown()))
    }

    pub(super) fn find(&self, text: &str) -> Option<Pos2> {
        self.words
            .iter()
            .filter(|(words, _)| words == text)
            .map(|(_, rect)| rect.center())
            .min_by(|a, b| {
                (a.x > COLUMN, a.y)
                    .partial_cmp(&(b.x > COLUMN, b.y))
                    .expect("real")
            })
    }

    /// The white frames on screen.
    pub(super) fn frames(&self) -> usize {
        self.outlines.len()
    }

    pub(super) fn shown(&self) -> Vec<&str> {
        self.words.iter().map(|(words, _)| words.as_str()).collect()
    }

    pub(super) fn move_to(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
    }

    pub(super) fn pointer(&mut self, at: Pos2, pressed: bool) {
        self.frame(vec![
            Event::PointerMoved(at),
            Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            },
        ]);
    }

    pub(super) fn click(&mut self, at: Pos2) {
        self.move_to(at);
        self.pointer(at, true);
        self.pointer(at, false);
        self.settle();
    }

    pub(super) fn click_on(&mut self, text: &str) {
        let at = self.at(text);
        self.click(at);
    }

    /// Clicks the widget that a screen reader would name `name` in `role`, where
    /// it is drawn. For controls whose words are not painted as text (switches, fields).
    pub(super) fn click_named(&mut self, name: &str, role: egui::Role) {
        let at = self
            .boxes
            .iter()
            .find(|(label, found, _)| label == name && *found == role)
            .map(|(_, _, at)| at.center())
            .unwrap_or_else(|| panic!("{name:?} ({role:?}) is not shown: {:?}", self.names));
        self.click(at);
    }

    /// Clicks the lowest text that reads `text`: a title and a button may share words, and the button is under its title.
    pub(super) fn click_last_on(&mut self, text: &str) {
        let at = self
            .words
            .iter()
            .filter(|(words, _)| words == text)
            .map(|(_, rect)| rect.center())
            .max_by(|a, b| {
                (a.x > COLUMN, a.y)
                    .partial_cmp(&(b.x > COLUMN, b.y))
                    .expect("real")
            })
            .unwrap_or_else(|| panic!("{text:?} is not shown: {:?}", self.shown()));
        self.click(at);
    }

    /// Presses at `from` and takes the pointer to `to`, still held.
    pub(super) fn drag_to(&mut self, from: Pos2, to: Pos2) {
        self.move_to(from);
        self.pointer(from, true);
        for step in 1..=10 {
            self.move_to(from + (to - from) * (step as f32 / 10.0));
        }
        self.settle();
    }

    pub(super) fn drop_at(&mut self, at: Pos2) {
        self.pointer(at, false);
        self.settle();
    }

    pub(super) fn press_with(&mut self, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            }]);
        }
        self.settle();
    }

    pub(super) fn press(&mut self, key: Key) {
        self.press_with(key, Modifiers::NONE);
    }

    pub(super) fn shift(&mut self, key: Key) {
        self.press_with(key, Modifiers::SHIFT);
    }

    pub(super) fn type_text(&mut self, text: &str) {
        self.frame(vec![Event::Text(text.to_string())]);
        self.settle();
    }

    /// The ids in the file's order.
    pub(super) fn ids(&self) -> Vec<String> {
        self.handles
            .store
            .list()
            .into_iter()
            .map(|d| d.id)
            .collect()
    }

    /// The ids of the open deck as its grid is read, row by row.
    pub(super) fn read_order(&self) -> Vec<String> {
        let ids: Vec<String> = self
            .view
            .page_items(&super::Snapshot::read(&self.handles, 0.0))
            .into_iter()
            .map(|Item::Stored(id)| id)
            .collect();
        let mut placed: Vec<_> = self.view.keyboard.cells.places.iter().zip(ids).collect();
        placed.sort();
        placed.into_iter().map(|(_, id)| id).collect()
    }

    /// Where the button `id` was put in the deck: its row and column.
    pub(super) fn place_of(&self, id: &str) -> Option<(u32, u32)> {
        let list = self.handles.store.list();
        let found = list.iter().find(|d| d.id == id).expect("stored");
        found.place.at.map(|at| (at.row, at.column))
    }

    /// The size the file holds for the button `id`, when it is not its normal one.
    pub(super) fn size_of(&self, id: &str) -> Option<(u32, u32)> {
        let list = self.handles.store.list();
        let found = list.iter().find(|d| d.id == id).expect("stored");
        found.place.size.map(|size| (size.wide, size.high))
    }

    /// Each button's id and deck, in the file's order.
    pub(super) fn decks_of(&self) -> Vec<(String, String)> {
        self.handles
            .store
            .list()
            .into_iter()
            .map(|d| (d.id, d.group))
            .collect()
    }

    pub(super) fn label_of(&self, id: &str) -> String {
        let list = self.handles.store.list();
        let found = list.iter().find(|d| d.id == id).expect("stored");
        found.label.clone()
    }

    pub(super) fn open(&self) -> &str {
        self.view.open.as_deref().unwrap_or("")
    }

    pub(super) fn chosen(&self) -> Option<&str> {
        match &self.view.chosen {
            Some(Item::Stored(id)) => Some(id),
            _ => None,
        }
    }

    pub(super) fn deck_is_chosen(&self) -> bool {
        self.view.chosen.is_none()
    }

    /// Tab until the control of `name` has the keyboard, within `steps` presses.
    pub(super) fn tab_to_within(&mut self, name: &str, steps: usize) {
        for _ in 0..steps {
            if self.ctx.memory(|m| m.focused()) == Some(id(name)) {
                return;
            }
            self.press(Key::Tab);
        }
        panic!("{name} is not reached: {:?}", self.shown());
    }

    pub(super) fn text_field_has_the_keyboard(&self) -> bool {
        self.ctx.text_edit_focused()
    }
}

pub(super) fn id(name: &str) -> egui::Id {
    egui::Id::NULL.with(name)
}

pub(super) fn collect(shape: &Shape, clip: Rect, words: &mut Vec<(String, Rect)>) {
    match shape {
        Shape::Text(text) => {
            let rect = text.visual_bounding_rect();
            if clip.intersects(rect) {
                words.push((text.galley.text().to_owned(), rect));
            }
        }
        Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, clip, words)),
        _ => {}
    }
}

pub(super) fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

pub(super) const THREE: &[(&str, &str)] =
    &[("aa", "One"), ("bb", "One"), ("xx", "Two"), ("yy", "Three")];
