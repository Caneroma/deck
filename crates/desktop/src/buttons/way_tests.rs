//! The tests of "New button" as the way: the sheet, its pages, the watch, the
//! script pages, "This is your button" and the big editor of a script, frame by
//! frame, with the pointer and with the keyboard. The harness is in
//! `screen_tests`. The way's Change and Show it once are in `change`.

mod change;
mod column;
mod experimental;
mod first;
mod flight;
mod keyboard_once;
mod last;
mod levels;
mod media;
mod option_way;
mod script_way;
mod timer;
mod way;

use std::path::PathBuf;

use deck_host::macros::MacroRegistry;
use eframe::egui;

use super::files::{Asker, Files};
use super::screen_tests::*;
use deck_host::programs::look::{Look, Seen, Way};
use eframe::egui::Key;
use eframe::egui::{Event, Modifiers, pos2, vec2};
use std::sync::mpsc::Sender;

pub(super) fn last(screen: &Screen) -> deck_host::macros::MacroDefinition {
    let list = screen.handles.store.list();
    let new = |d: &&deck_host::macros::MacroDefinition| {
        !["aa", "bb", "xx", "yy"].contains(&d.id.as_str())
    };
    list.iter().rfind(new).expect("a new button").clone()
}

pub(super) fn file(screen: &Screen) -> String {
    std::fs::read_to_string(&screen.path).expect("read")
}

/// A screen with buttons written by hand in `toml`.
fn written(toml: &str) -> Screen {
    let mut screen = Screen::with(&[]);
    let registry = MacroRegistry::from_toml(toml).expect("valid buttons");
    std::fs::write(&screen.path, toml).expect("written");
    screen.handles.service.replace_registry(registry);
    screen.settle();
    screen
}

/// Lets the thread that waits for the file window answer.
pub(super) fn answered(screen: &mut Screen) {
    for _ in 0..200 {
        screen.frame(Vec::new());
        if !screen.view.files.waiting() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    screen.settle();
}

pub(super) fn file_window(
    answer: Result<Option<PathBuf>, deck_host::programs::NoFileWindow>,
) -> Files {
    let ask: Asker = std::sync::Arc::new(move |_, _| answer.clone());
    Files::answering(Some(ask))
}

pub(super) fn seen(way: Way, name: &str) -> Seen {
    Seen {
        way,
        program: None,
        name: name.into(),
        shown: name.into(),
        since_ms: 0,
        command: String::new(),
        args: Vec::new(),
    }
}

pub(super) fn quiet() -> Look {
    Look::default()
}

pub(super) fn heard(name: &str) -> Look {
    Look {
        seen: vec![seen(Way::Records, name)],
        unread: Vec::new(),
    }
}

/// Sends each look and lets half a second of the window's clock pass after it.
pub(super) fn send(screen: &mut Screen, looks: &Sender<Look>, each: Vec<Look>) {
    for look in each {
        looks.send(look).expect("the dialog reads the looks");
        for _ in 0..15 {
            screen.frame(Vec::new());
        }
    }
}

/// Scrolls the column down, to the part of it that is below the fold.
pub(super) fn scroll_the_column_down(screen: &mut Screen) {
    let at = pos2(1000.0, 400.0);
    screen.move_to(at);
    screen.frame(vec![Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -2000.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: Modifiers::NONE,
    }]);
    screen.settle();
}
