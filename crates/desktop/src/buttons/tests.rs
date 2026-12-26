//! The section's state: what a delete, an undo, a new button and a deck
//! deletion do to the window and to the stored buttons.

use deck_host::macros::{MacroRegistry, MacroService, MacroSettings, MacroStore};
use eframe::egui;

use super::ButtonsView;
use super::Snapshot;
use super::model::Item;

pub(super) fn store_with(dir: &std::path::Path, buttons: &[(&str, &str)]) -> MacroStore {
    let mut text = String::new();
    for (id, group) in buttons {
        text.push_str(&format!(
            "[[macros]]\nid = \"{id}\"\nlabel = \"{id}\"\ngroup = \"{group}\"\ncommand = \"prog\"\n\n"
        ));
    }
    let registry = MacroRegistry::from_toml(&text).expect("valid buttons");
    let service = MacroService::new(registry, MacroSettings::default());
    MacroStore::new(dir.join("macros.toml"), service)
}

pub(super) fn snapshot(store: &MacroStore) -> Snapshot {
    Snapshot {
        defs: store.list(),
        runs: Vec::new(),
        states: Vec::new(),
        now: 0,
        clock: 0.0,
    }
}

pub(super) fn ids(store: &MacroStore) -> Vec<String> {
    store.list().into_iter().map(|d| d.id).collect()
}

/// A view that has read the store once, with its pages in the stored order.
pub(super) fn view_of(store: &MacroStore) -> ButtonsView {
    let mut view = ButtonsView::new();
    view.sync(&snapshot(store));
    view
}

#[test]
fn deleting_the_last_button_of_a_page_keeps_the_empty_deck_and_undo_fills_it_again() {
    let dir = tempfile::tempdir().expect("temp dir");
    let store = store_with(dir.path(), &[("a", "One"), ("b", "Two"), ("c", "Three")]);
    let mut view = view_of(&store);
    assert_eq!(view.order, ["One", "Two", "Three"]);
    view.open = Some("Two".into());
    view.chosen = Some(Item::Stored("b".into()));

    view.delete_chosen(&store, &snapshot(&store));
    view.sync(&snapshot(&store));
    assert_eq!(ids(&store), ["a", "c"]);
    assert_eq!(view.order, ["One", "Two", "Three"]);
    assert_eq!(view.open.as_deref(), Some("Two"));
    assert_eq!(view.chosen, None, "the deck is chosen");

    view.apply_undo(&store, &snapshot(&store));
    view.sync(&snapshot(&store));
    assert_eq!(ids(&store), ["a", "b", "c"]);
    assert_eq!(view.order, ["One", "Two", "Three"]);
    assert_eq!(view.chosen, Some(Item::Stored("b".into())));
    assert!(view.fresh.is_empty(), "a filled deck is a stored one again");
}

#[test]
fn deleting_a_button_in_the_middle_of_a_page_and_undo_keep_its_place() {
    let dir = tempfile::tempdir().expect("temp dir");
    let store = store_with(dir.path(), &[("a", "One"), ("b", "One"), ("c", "One")]);
    let mut view = view_of(&store);
    view.chosen = Some(Item::Stored("b".into()));
    view.delete_chosen(&store, &snapshot(&store));
    assert_eq!(ids(&store), ["a", "c"]);
    assert_eq!(view.order, ["One"]);
    view.apply_undo(&store, &snapshot(&store));
    assert_eq!(ids(&store), ["a", "b", "c"]);
}

#[test]
fn deleting_a_page_with_a_new_button_and_undo_brings_back_its_buttons_and_the_new_one() {
    let dir = tempfile::tempdir().expect("temp dir");
    let store = store_with(dir.path(), &[("a", "One"), ("x", "Two"), ("b", "One")]);
    let mut view = view_of(&store);
    view.open = Some("One".into());
    view.delete_page(&store, &snapshot(&store));
    assert_eq!(ids(&store), ["x"]);
    assert_eq!(view.order, ["Two"]);

    view.apply_undo(&store, &snapshot(&store));
    assert_eq!(ids(&store), ["a", "x", "b"]);
    assert_eq!(view.order, ["One", "Two"]);
    assert_eq!(view.open.as_deref(), Some("One"));
}

#[test]
fn renaming_a_page_to_a_name_another_page_has_is_refused_and_nothing_is_written() {
    let dir = tempfile::tempdir().expect("temp dir");
    let store = store_with(dir.path(), &[("a", "One"), ("x", "Two")]);
    let mut view = view_of(&store);
    view.open = Some("One".into());
    view.naming = Some(super::deck_panel::Naming {
        page: "One".into(),
        text: "Two".into(),
        taken: true,
    });
    view.commit_naming(&store, &snapshot(&store));
    let groups: Vec<String> = store.list().into_iter().map(|d| d.group).collect();
    assert_eq!(groups, ["One", "Two"]);
    assert_eq!(view.order, ["One", "Two"]);
}

#[test]
fn renaming_a_page_writes_its_new_name_to_the_store_and_the_window() {
    let dir = tempfile::tempdir().expect("temp dir");
    let store = store_with(dir.path(), &[("a", "One"), ("x", "Two")]);
    let mut view = view_of(&store);
    view.open = Some("One".into());
    view.rename(&store, &snapshot(&store), "One", "Music");
    let groups: Vec<String> = store.list().into_iter().map(|d| d.group).collect();
    assert_eq!(groups, ["Music", "Two"]);
    assert_eq!(view.order, ["Music", "Two"]);
    assert_eq!(view.open.as_deref(), Some("Music"));
}

#[test]
fn deleting_a_button_chooses_the_one_that_took_its_place_and_the_last_one_past_the_end() {
    let dir = tempfile::tempdir().expect("temp dir");
    let store = store_with(dir.path(), &[("a", "One"), ("b", "One"), ("c", "One")]);
    let mut view = view_of(&store);
    view.open = Some("One".into());
    view.chosen = Some(Item::Stored("b".into()));
    view.delete_chosen(&store, &snapshot(&store));
    assert_eq!(view.chosen, Some(Item::Stored("c".into())));
    view.chosen = Some(Item::Stored("c".into()));
    view.delete_chosen(&store, &snapshot(&store));
    assert_eq!(view.chosen, Some(Item::Stored("a".into())));
}

#[test]
fn opening_a_deck_chooses_the_deck() {
    let dir = tempfile::tempdir().expect("temp dir");
    let store = store_with(dir.path(), &[("a", "One"), ("b", "Two"), ("c", "Two")]);
    let mut view = view_of(&store);
    view.chosen = Some(Item::Stored("a".into()));
    view.open_page("Two".into());
    assert_eq!(view.chosen, None);
    assert_eq!(view.open.as_deref(), Some("Two"));
}

/// Drives the real section headless: one egui pass per call, at the given time, with the given input.
fn run_frame(
    ctx: &egui::Context,
    view: &mut ButtonsView,
    handles: &crate::host::MacroHandles,
    time: f64,
    events: Vec<egui::Event>,
) {
    let input = egui::RawInput {
        time: Some(time),
        events,
        screen_rect: Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(1200.0, 760.0),
        )),
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        view.show(ui, handles, None, "Buttons", "line");
    });
    output.textures_delta.clear();
}

/// The centre of the second key of a 1200 x 760 window's deck: the first row, second place.
const SECOND_KEY: egui::Pos2 = egui::pos2(350.0, 224.0);

fn click_at(pos: egui::Pos2) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        },
    ]
}

/// A window with three buttons on one page and a delete whose Undo bar is shown at t = 1 s.
fn with_undo_bar_shown(
    dir: &std::path::Path,
) -> (
    egui::Context,
    ButtonsView,
    crate::host::MacroHandles,
    MacroStore,
) {
    let mut text = String::new();
    for id in ["a", "b", "c"] {
        text.push_str(&format!(
            "[[macros]]\nid = \"{id}\"\nlabel = \"{id}\"\ngroup = \"One\"\ncommand = \"prog\"\n\n"
        ));
    }
    let registry = MacroRegistry::from_toml(&text).expect("valid buttons");
    let service = MacroService::new(registry, MacroSettings::default());
    let store = MacroStore::new(dir.join("macros.toml"), service.clone());
    let handles = crate::host::MacroHandles {
        store: std::sync::Arc::new(MacroStore::new(dir.join("macros.toml"), service.clone())),
        service,
    };
    let ctx = egui::Context::default();
    let mut fonts = egui::FontDefinitions::default();
    crate::look::fonts::add_to(&mut fonts);
    ctx.set_fonts(fonts);
    let mut view = ButtonsView::new();
    run_frame(&ctx, &mut view, &handles, 0.5, Vec::new());
    view.chosen = Some(Item::Stored("b".into()));
    let snap = Snapshot {
        defs: store.list(),
        runs: Vec::new(),
        states: Vec::new(),
        now: 0,
        clock: 1.0,
    };
    view.delete_chosen(&store, &snap);
    run_frame(&ctx, &mut view, &handles, 2.0, Vec::new());
    (ctx, view, handles, store)
}

/// A pointer that has been over the key for a frame, as a real mouse is before it is pressed.
fn hover_over_second_key(
    ctx: &egui::Context,
    view: &mut ButtonsView,
    handles: &crate::host::MacroHandles,
    time: f64,
) {
    run_frame(
        ctx,
        view,
        handles,
        time,
        vec![egui::Event::PointerMoved(SECOND_KEY)],
    );
}

#[test]
fn a_click_in_the_frame_the_undo_bar_goes_away_chooses_the_button_under_it() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (ctx, mut view, handles, _store) = with_undo_bar_shown(dir.path());
    assert!(view.undo.is_some(), "the bar is up at 2 s");
    view.chosen = None;
    hover_over_second_key(&ctx, &mut view, &handles, 2.4);
    assert!(view.undo.is_some(), "the bar is still up at 2.4 s");
    // 7.5 s: 6.5 s after the delete, so the bar has gone in this very frame.
    run_frame(&ctx, &mut view, &handles, 7.5, click_at(SECOND_KEY));
    assert_eq!(view.chosen, Some(Item::Stored("c".into())));
}

#[test]
fn a_press_before_and_a_release_after_the_bar_goes_away_still_chooses_the_button() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (ctx, mut view, handles, _store) = with_undo_bar_shown(dir.path());
    view.chosen = None;
    hover_over_second_key(&ctx, &mut view, &handles, 2.4);
    let press = vec![egui::Event::PointerButton {
        pos: SECOND_KEY,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    }];
    run_frame(&ctx, &mut view, &handles, 7.5, press);
    let release = vec![egui::Event::PointerButton {
        pos: SECOND_KEY,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    }];
    run_frame(&ctx, &mut view, &handles, 7.6, release);
    assert_eq!(view.chosen, Some(Item::Stored("c".into())));
}

#[test]
fn moving_a_page_down_stores_the_order_of_the_pages_and_their_buttons() {
    let dir = tempfile::tempdir().expect("temp dir");
    let store = store_with(dir.path(), &[("a", "One"), ("x", "Two"), ("y", "Three")]);
    let mut view = view_of(&store);
    view.move_page(&store, &snapshot(&store), 0, 2);
    assert_eq!(view.order, ["Two", "Three", "One"]);
    assert_eq!(ids(&store), ["x", "y", "a"]);
}

#[test]
fn moving_a_page_up_puts_its_buttons_back_in_front_of_the_page_it_passed() {
    let dir = tempfile::tempdir().expect("temp dir");
    let store = store_with(dir.path(), &[("a", "One"), ("x", "Two"), ("y", "Three")]);
    let mut view = view_of(&store);
    view.move_page(&store, &snapshot(&store), 2, 0);
    assert_eq!(view.order, ["Three", "One", "Two"]);
    assert_eq!(ids(&store), ["y", "a", "x"]);
}

#[test]
fn deleting_a_page_and_undoing_it_keeps_the_order_of_the_other_pages() {
    let dir = tempfile::tempdir().expect("temp dir");
    let store = store_with(dir.path(), &[("a", "One"), ("x", "Two"), ("y", "Three")]);
    let mut view = view_of(&store);
    view.open = Some("Two".into());
    view.delete_page(&store, &snapshot(&store));
    assert_eq!(view.order, ["One", "Three"]);
    assert_eq!(ids(&store), ["a", "y"]);
    view.apply_undo(&store, &snapshot(&store));
    assert_eq!(view.order, ["One", "Two", "Three"]);
    assert_eq!(ids(&store), ["a", "x", "y"]);
    assert_eq!(view.open.as_deref(), Some("Two"));
}

#[test]
fn a_closed_window_takes_its_bars_and_holds_along_and_leaves_the_work() {
    let dir = tempfile::tempdir().expect("temp dir");
    let store = store_with(dir.path(), &[("a", "One")]);
    let mut view = view_of(&store);
    view.notice("Saved".to_string(), 500.0);
    view.delete_chosen(&store, &snapshot(&store));
    view.edit.recording = true;
    view.edit.saved_at = Some(500.0);
    let open = view.open.clone();

    view.window_closed();

    assert!(view.message.is_none() && view.undo.is_none());
    assert!(!view.edit.recording && view.edit.saved_at.is_none());
    assert!(view.drag.is_none() && view.all_decks.is_none());
    assert_eq!(view.open, open, "the same deck is open in the next window");
}

/// The real section over `buttons`, with the fonts it draws with.
fn headless(
    dir: &std::path::Path,
    buttons: &[(&str, &str)],
) -> (egui::Context, crate::host::MacroHandles) {
    let mut text = String::new();
    for (id, group) in buttons {
        text.push_str(&format!(
            "[[macros]]\nid = \"{id}\"\nlabel = \"{id}\"\ngroup = \"{group}\"\ncommand = \"prog\"\n\n"
        ));
    }
    let registry = MacroRegistry::from_toml(&text).expect("valid buttons");
    let service = MacroService::new(registry, MacroSettings::default());
    let handles = crate::host::MacroHandles {
        store: std::sync::Arc::new(MacroStore::new(dir.join("macros.toml"), service.clone())),
        service,
    };
    let ctx = egui::Context::default();
    let mut fonts = egui::FontDefinitions::default();
    crate::look::fonts::add_to(&mut fonts);
    ctx.set_fonts(fonts);
    (ctx, handles)
}

#[test]
fn the_section_draws_with_no_buttons_at_all() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (ctx, handles) = headless(dir.path(), &[]);
    let mut view = ButtonsView::new();
    for frame in 0..3 {
        run_frame(&ctx, &mut view, &handles, f64::from(frame), Vec::new());
    }
    assert!(view.order.is_empty() && view.open.is_none());
}

#[test]
fn the_last_button_can_be_deleted_brought_back_and_deleted_again() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (ctx, handles) = headless(dir.path(), &[("a", "One")]);
    let store = handles.store.clone();
    let mut view = ButtonsView::new();
    run_frame(&ctx, &mut view, &handles, 0.5, Vec::new());
    view.chosen = Some(Item::Stored("a".into()));
    view.delete_chosen(&store, &snapshot(&store));
    run_frame(&ctx, &mut view, &handles, 1.0, Vec::new());
    assert_eq!(view.order, ["One"]);
    assert!(view.chosen.is_none() && ids(&store).is_empty());

    view.apply_undo(&store, &snapshot(&store));
    run_frame(&ctx, &mut view, &handles, 1.5, Vec::new());
    assert_eq!(ids(&store), ["a"]);

    view.chosen = Some(Item::Stored("a".into()));
    view.delete_chosen(&store, &snapshot(&store));
    run_frame(&ctx, &mut view, &handles, 2.0, Vec::new());
    assert!(ids(&store).is_empty());
    view.delete_page(&store, &snapshot(&store));
    run_frame(&ctx, &mut view, &handles, 2.5, Vec::new());
    assert!(view.order.is_empty() && view.open.is_none());
}

#[test]
fn the_last_deck_can_be_deleted_while_it_is_shown() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (ctx, handles) = headless(dir.path(), &[]);
    let store = handles.store.clone();
    let mut view = ButtonsView::new();
    view.new_page();
    run_frame(&ctx, &mut view, &handles, 0.5, Vec::new());
    view.delete_page(&store, &snapshot(&store));
    run_frame(&ctx, &mut view, &handles, 1.0, Vec::new());
    assert!(view.order.is_empty() && view.open.is_none());
}

#[test]
fn a_button_deleted_while_it_is_dragged_is_let_go_and_stays_deleted() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (ctx, handles) = headless(dir.path(), &[("a", "One"), ("b", "One")]);
    let store = handles.store.clone();
    let mut view = ButtonsView::new();
    run_frame(&ctx, &mut view, &handles, 0.5, Vec::new());
    view.drag = Some(super::deck::Drag {
        item: Item::Stored("b".into()),
        press: egui::pos2(0.0, 0.0),
        grab: egui::vec2(0.0, 0.0),
        lifted: true,
        at: egui::vec2(0.0, 0.0),
        over: None,
        target: None,
    });
    store.remove("b").expect("removed");
    run_frame(&ctx, &mut view, &handles, 1.0, Vec::new());
    assert!(view.drag.is_none() && view.landing.is_none());
    assert!(view.message.is_none(), "nothing was written for it");
    assert_eq!(ids(&store), ["a"]);
}

#[test]
fn a_move_from_a_place_the_row_no_longer_has_changes_nothing() {
    let dir = tempfile::tempdir().expect("temp dir");
    let store = store_with(dir.path(), &[("a", "One")]);
    let mut view = view_of(&store);
    view.move_page(&store, &snapshot(&store), 2, 0);
    view.move_page(&store, &snapshot(&store), 0, 3);
    assert_eq!(view.order, ["One"]);
    assert!(view.message.is_none());
}
