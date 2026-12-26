//! The side menu of the PC window: a sunk
//! panel 212px wide with the name "DrawerDeck", the entries, and at the bottom the
//! count of connected devices, under a thin line the version with its update
//! button (`update_words.rs`), and Quit. Up and down move between the entries,
//! Enter or Space opens one, and right opens it and goes into the section. While
//! the host starts or could not start the entries
//! are there but do not respond, the count says so and the version has no button.

use eframe::egui::{
    self, Align2, Color32, Event, Id, Key as KeyCode, Margin, Rect, RichText, Sense, Stroke,
    UiBuilder, WidgetInfo, pos2, vec2,
};

use crate::look::colors::{CONNECTED, CYAN, LINE, PANEL, RUNNING, SOFT, TEXT, TRAY};
use crate::look::fonts;
use crate::look::key::{self, Button, Width, corners, picture};
use crate::sections::{MENU, Section};
use crate::update_ui::UiAction;
use crate::update_words::{MenuView, Step};

/// The menu is 212px wide.
pub const MENU_WIDTH: f32 = 212.0;
/// Each entry is 46px high, with 12px corners and a 22px picture.
const ENTRY_HEIGHT: f32 = 46.0;
const ENTRY_RADIUS: f32 = 12.0;
const PICTURE_SIZE: f32 = 22.0;
/// The name's space above and below its words: 4px above, 12px below.
const NAME_TOP: f32 = 4.0;
const NAME_BELOW: f32 = 12.0;
const NAME_SIZE: f32 = 19.0;
const ENTRY_SIZE: f32 = 15.0;
const COUNT_SIZE: f32 = 14.0;
/// The badge that shows an update, and the count's dot.
const BADGE_RADIUS: f32 = 3.5;
const DOT_SIZE: f32 = 8.0;
/// The dot and the count start 12px in, in line with the entries' pictures.
const COUNT_INSET: f32 = 12.0;
const COUNT_HEIGHT: f32 = 20.0;
/// Between the count, the version's block and Quit: the menu's gap, and 2px more
/// above Quit.
const BLOCK_GAP: f32 = 4.0;
const ABOVE_QUIT: f32 = 6.0;
/// The version's block: a thin line, 10px, the words, the buttons 8px under them
/// and from each other, and 12px below. Words and buttons keep 12px at each side.
const VERSION_SIZE: f32 = 14.0;
const VERSION_TOP: f32 = 10.0;
const VERSION_BOTTOM: f32 = 12.0;
const VERSION_SIDE: f32 = 12.0;
const VERSION_GAP: f32 = 8.0;
/// The key cap `?` at the right of Shortcuts: 26 by 22 points, with 9px corners.
const KEYCAP_WIDTH: f32 = 26.0;
const KEYCAP_HEIGHT: f32 = 22.0;
const KEYCAP_RADIUS: f32 = 9.0;
/// A button above Quit: a 44px face on a 4px side, with 14px words.
const VERSION_BUTTON_FACE: f32 = 44.0;
const VERSION_BUTTON_HEIGHT: f32 = VERSION_BUTTON_FACE + key::BUTTON.lip;

/// Where the host is: running (with the devices connected now), starting, or not running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    Running(usize),
    Starting,
    NotRunning,
}

/// What the menu shows for one frame.
pub struct SidebarView {
    pub section: Section,
    pub presence: Presence,
    /// A newer release is known; the Settings entry shows a dot.
    pub update_available: bool,
    /// A request waits and the window is not on Devices: the Devices entry shows an amber dot.
    pub attention: bool,
    /// What stands above Quit about the version.
    pub version: MenuView,
}

/// What the person asked for in the menu this frame.
#[derive(Debug, Default, PartialEq)]
pub struct SidebarOutcome {
    pub picked: Option<Section>,
    /// A button above Quit was pressed.
    pub update: Option<UiAction>,
    /// The row Shortcuts was pressed: the list of shortcuts opens.
    pub shortcuts: bool,
    /// Quit was pressed.
    pub quit: bool,
    /// Where the Quit entry is, for the panel that asks before quitting.
    pub quit_rect: Option<Rect>,
    /// Right was pressed: the keyboard goes into the picked section.
    pub into: bool,
}

/// The count's words for a presence.
pub fn count_words(presence: Presence) -> String {
    match presence {
        Presence::Running(connected) => connected_line(connected),
        Presence::Starting => "Starting".to_owned(),
        Presence::NotRunning => "Not running".to_owned(),
    }
}

/// The words under the menu: "No device connected", "1 device connected" or
/// "2 devices connected".
pub fn connected_line(count: usize) -> String {
    match count {
        0 => "No device connected".to_owned(),
        1 => "1 device connected".to_owned(),
        more => format!("{more} devices connected"),
    }
}

/// The dot is filled when a device is connected, and a hollow ring when none is.
pub fn dot_is_filled(presence: Presence) -> bool {
    matches!(presence, Presence::Running(count) if count > 0)
}

/// The picture of an entry: filled when it is the chosen one, outline otherwise.
pub fn picture_name(section: Section, chosen: bool) -> &'static str {
    let (filled, outline) = match section {
        Section::Decks => ("squares-four", "squares-four:o"),
        Section::Devices => ("device-mobile", "device-mobile:o"),
        Section::Pages => ("article", "article:o"),
        Section::Settings => ("gear-six", "gear-six:o"),
    };
    if chosen { filled } else { outline }
}

/// The entry up, down, Home or End move to from `current` of `count` entries.
/// None for other keys.
pub fn moved(current: usize, key: KeyCode, count: usize) -> Option<usize> {
    let last = count.saturating_sub(1);
    match key {
        KeyCode::ArrowDown => Some((current + 1).min(last)),
        KeyCode::ArrowUp => Some(current.saturating_sub(1)),
        KeyCode::Home => Some(0),
        KeyCode::End => Some(last),
        _ => None,
    }
}

/// Gives the keyboard to the menu entry of `section`.
pub fn focus_entry(ctx: &egui::Context, section: Section) {
    if let Some(index) = MENU.iter().position(|s| *s == section) {
        ctx.memory_mut(|m| m.request_focus(entry_id(index)));
    }
}

/// Whether `id` is one of the menu's: an entry, a button about the version, or Quit.
pub fn holds(id: Id) -> bool {
    // There are never more buttons about the version than entries.
    (0..MENU.len()).any(|index| entry_id(index) == id || update_id(index) == id)
        || id == shortcuts_id()
        || id == quit_id()
}

pub fn quit_id() -> Id {
    Id::NULL.with("drawerdeck-menu-quit")
}

pub fn shortcuts_id() -> Id {
    Id::NULL.with("drawerdeck-menu-shortcuts")
}

fn update_id(index: usize) -> Id {
    Id::NULL.with(("drawerdeck-menu-update", index))
}

/// Draws the side menu as a left panel. Must be called before the central panel.
pub fn show(ui: &mut egui::Ui, view: &SidebarView) -> SidebarOutcome {
    let frame = egui::Frame::NONE.fill(TRAY).inner_margin(Margin {
        left: 12,
        right: 12,
        top: 16,
        bottom: 16,
    });
    egui::Panel::left("drawerdeck_menu")
        .exact_size(MENU_WIDTH)
        // Without this the panel keeps a hidden handle at its edge that takes the keyboard.
        .resizable(false)
        .frame(frame)
        .show_separator_line(false)
        .show(ui, |ui| {
            let mut outcome = SidebarOutcome::default();
            ui.spacing_mut().item_spacing.y = 4.0;
            name(ui);
            let live = matches!(view.presence, Presence::Running(_));
            if live && let Some(section) = menu_keys(ui, view) {
                outcome.picked = Some(section);
                outcome.into = true;
            }
            for (index, section) in MENU.into_iter().enumerate() {
                let chosen = section == view.section;
                let badge = if section == Section::Devices && view.attention {
                    Some(RUNNING)
                } else if view.update_available && section == Section::Settings {
                    Some(CYAN)
                } else {
                    None
                };
                let picture = picture_name(section, chosen);
                if entry(
                    ui,
                    entry_id(index),
                    section.label(),
                    picture,
                    chosen,
                    badge,
                    live,
                ) && live
                {
                    outcome.picked = Some(section);
                }
            }
            let bottom = bottom_of_menu(ui, view);
            outcome.update = bottom.update;
            outcome.shortcuts = bottom.shortcuts;
            outcome.quit = bottom.quit;
            outcome.quit_rect = Some(bottom.quit_rect);
            outcome
        })
        .inner
}

/// What stands at the foot of the menu, and what was pressed there.
struct Bottom {
    update: Option<UiAction>,
    shortcuts: bool,
    quit: bool,
    quit_rect: Rect,
}

/// The count, the version's block and Quit, placed from the menu's foot upwards
/// and drawn from the top down, so that Tab reaches a button above Quit first.
fn bottom_of_menu(ui: &mut egui::Ui, view: &SidebarView) -> Bottom {
    let live = matches!(view.presence, Presence::Running(_));
    let area = ui.max_rect();
    let buttons: &[Step] = if live { &view.version.steps } else { &[] };
    let inner = area.width() - 2.0 * VERSION_SIDE;
    let line = ui.painter().layout(
        view.version.line.clone(),
        fonts::text(VERSION_SIZE),
        SOFT,
        inner,
    );
    let block = 1.0
        + VERSION_TOP
        + line.size().y
        + buttons.len() as f32 * (VERSION_GAP + VERSION_BUTTON_HEIGHT)
        + VERSION_BOTTOM;
    let quit_rect = Rect::from_min_max(pos2(area.left(), area.bottom() - ENTRY_HEIGHT), area.max);
    let shortcuts_rect = quit_rect.translate(vec2(0.0, -ENTRY_HEIGHT));
    let block_top = shortcuts_rect.top() - ABOVE_QUIT - block;
    let count = Rect::from_min_size(
        pos2(area.left(), block_top - BLOCK_GAP - COUNT_HEIGHT),
        vec2(area.width(), COUNT_HEIGHT),
    );
    count_line(
        &mut ui.new_child(UiBuilder::new().max_rect(count)),
        &count_words(view.presence),
        dot_is_filled(view.presence),
    );

    ui.painter()
        .hline(area.x_range(), block_top + 0.5, Stroke::new(1.0, LINE));
    let words = Rect::from_min_size(
        pos2(area.left() + VERSION_SIDE, block_top + 1.0 + VERSION_TOP),
        vec2(inner, line.size().y),
    );
    ui.new_child(UiBuilder::new().max_rect(words))
        .add(egui::Label::new(line));
    let mut update = None;
    let mut top = words.bottom();
    for (index, step) in buttons.iter().enumerate() {
        top += VERSION_GAP;
        let spot = Rect::from_min_size(pos2(words.left(), top), vec2(inner, VERSION_BUTTON_HEIGHT));
        let button = Button {
            words: Some(step.words),
            words_size: VERSION_SIZE,
            tint: step.tint,
            lit: step.lit,
            enabled: step.enabled,
            width: Width::Exact(inner, VERSION_BUTTON_FACE),
            ..Button::new(update_id(index), step.words)
        };
        let hit = key::button(&mut ui.new_child(UiBuilder::new().max_rect(spot)), &button);
        key::keep_arrows(ui, &hit.response);
        if hit.acted {
            update = Some(step.action);
        }
        top += VERSION_BUTTON_HEIGHT;
    }

    // Shortcuts is the row above Quit: it lists the keys and gestures, so it works also
    // while the host is not up.
    let shortcuts = shortcuts_row(&mut ui.new_child(UiBuilder::new().max_rect(shortcuts_rect)));
    let quit = quit_row(
        &mut ui.new_child(UiBuilder::new().max_rect(quit_rect)),
        live,
    );
    Bottom {
        update,
        shortcuts,
        quit: quit.0,
        quit_rect: quit.1,
    }
}

/// The row Shortcuts: the keyboard picture, its words, and at its right the key cap
/// `?`. Returns whether it was pressed (a click, Enter or Space).
fn shortcuts_row(ui: &mut egui::Ui) -> bool {
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), ENTRY_HEIGHT), Sense::hover());
    let id = shortcuts_id();
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    key::keep_arrows(ui, &response);
    let (acted, down) = key::press(ui, id, true, &response);
    paint_row(
        ui,
        rect,
        "Shortcuts",
        "keyboard",
        response.hovered() || down,
        false,
        None,
    );
    let cap = Rect::from_min_size(
        pos2(
            rect.right() - 12.0 - KEYCAP_WIDTH,
            rect.center().y - KEYCAP_HEIGHT / 2.0,
        ),
        vec2(KEYCAP_WIDTH, KEYCAP_HEIGHT),
    );
    let painter = ui.painter();
    painter.rect_filled(cap, corners(KEYCAP_RADIUS), TRAY);
    painter.text(
        cap.center(),
        Align2::CENTER_CENTER,
        "?",
        fonts::text(COUNT_SIZE),
        SOFT,
    );
    if response.has_focus() && key::keyboard_in_use(ui) {
        key::outline(ui.painter(), rect, ENTRY_RADIUS);
    }
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, "Shortcuts"));
    acted
}

fn entry_id(index: usize) -> Id {
    Id::unique(("drawerdeck-menu", index))
}

/// The name "DrawerDeck" at the top of the menu, 19px medium.
fn name(ui: &mut egui::Ui) {
    let height = NAME_TOP + NAME_SIZE * 1.15 + NAME_BELOW;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter().text(
        pos2(rect.left() + 12.0, rect.top() + NAME_TOP),
        Align2::LEFT_TOP,
        "DrawerDeck",
        fonts::medium(NAME_SIZE),
        TEXT,
    );
}

/// The keys on the menu, before it is drawn: up and down go from entry to entry,
/// the version's button and Quit included. Right on a section's entry returns
/// that section, to be opened with the keyboard in it.
fn menu_keys(ui: &egui::Ui, view: &SidebarView) -> Option<Section> {
    let entries: Vec<Id> = (0..MENU.len())
        .map(entry_id)
        .chain((0..view.version.steps.len()).map(update_id))
        .chain([shortcuts_id(), quit_id()])
        .collect();
    let focused = ui.ctx().memory(|m| m.focused())?;
    let current = entries.iter().position(|id| *id == focused)?;
    let typed = ui.input(|i| {
        i.events.iter().find_map(|event| match event {
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if modifiers.is_none() => Some(*key),
            _ => None,
        })
    })?;
    let arrow = matches!(
        typed,
        KeyCode::ArrowUp | KeyCode::ArrowDown | KeyCode::ArrowLeft | KeyCode::ArrowRight
    );
    if arrow {
        // The arrows go where the menu says, not to whatever lies that way.
        ui.ctx()
            .memory_mut(|m| m.move_focus(egui::FocusDirection::None));
    }
    if let Some(next) = moved(current, typed, entries.len()) {
        ui.ctx().memory_mut(|m| m.request_focus(entries[next]));
    }
    if typed != KeyCode::ArrowRight {
        return None;
    }
    let section = *MENU.get(current)?;
    if section != Section::Decks {
        // The next in the order after Quit is the section's first control.
        ui.ctx().memory_mut(|m| {
            m.request_focus(quit_id());
            m.move_focus(egui::FocusDirection::Next);
        });
    }
    Some(section)
}

/// One entry: its picture and name, the chosen one on a panel, and a dot when
/// `badge` is set. Returns true when it was opened (a click, Enter or Space). An
/// entry that is not `live` cannot be pressed or reached with Tab.
fn entry(
    ui: &mut egui::Ui,
    id: Id,
    label: &str,
    picture_name: &'static str,
    chosen: bool,
    badge: Option<Color32>,
    live: bool,
) -> bool {
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), ENTRY_HEIGHT), Sense::hover());
    let sense = if live { Sense::click() } else { Sense::hover() };
    let response = ui
        .interact(rect, id, sense)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    key::keep_arrows(ui, &response);
    let (acted, down) = key::press(ui, id, live, &response);
    paint_row(ui, rect, label, picture_name, chosen || down, chosen, badge);
    if response.has_focus() && key::keyboard_in_use(ui) {
        key::outline(ui.painter(), rect, ENTRY_RADIUS);
    }
    let name = label.to_owned();
    response.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, chosen, name.clone()));
    acted
}

/// Quit: the same look as an entry, last in the order of Tab, named "Quit" for
/// screen readers. Returns whether it was pressed (a click, Enter or Space) and its
/// place. Quitting itself, and the question before it, are the window's.
fn quit_row(ui: &mut egui::Ui, live: bool) -> (bool, Rect) {
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), ENTRY_HEIGHT), Sense::hover());
    let id = quit_id();
    let sense = if live { Sense::click() } else { Sense::hover() };
    let response = ui
        .interact(rect, id, sense)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    key::keep_arrows(ui, &response);
    let (acted, down) = key::press(ui, id, live, &response);
    paint_row(
        ui,
        rect,
        "Quit",
        "power:o",
        (response.hovered() && live) || down,
        false,
        None,
    );
    if response.has_focus() && key::keyboard_in_use(ui) {
        key::outline(ui.painter(), rect, ENTRY_RADIUS);
    }
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, live, "Quit"));
    (acted, rect)
}

/// Paints one entry's panel, picture, name and dot. `panel` puts the panel behind it.
fn paint_row(
    ui: &egui::Ui,
    rect: Rect,
    label: &str,
    picture_name: &'static str,
    panel: bool,
    chosen: bool,
    badge: Option<Color32>,
) {
    let painter = ui.painter();
    if panel {
        painter.rect_filled(rect, corners(ENTRY_RADIUS), PANEL);
    }
    let ink = if chosen { TEXT } else { SOFT };
    let picture_centre = pos2(rect.left() + 12.0 + PICTURE_SIZE / 2.0, rect.center().y);
    picture(painter, picture_centre, picture_name, PICTURE_SIZE, ink);
    let font = if chosen {
        fonts::medium(ENTRY_SIZE)
    } else {
        fonts::text(ENTRY_SIZE)
    };
    painter.text(
        pos2(rect.left() + 12.0 + PICTURE_SIZE + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        ink,
    );
    if let Some(colour) = badge {
        painter.circle_filled(
            pos2(rect.right() - 16.0, rect.center().y),
            BADGE_RADIUS,
            colour,
        );
    }
}

/// The dot and the words under the menu: the number of devices, or Starting or Not running.
fn count_line(ui: &mut egui::Ui, words: &str, filled: bool) {
    ui.spacing_mut().interact_size.y = COUNT_HEIGHT;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.add_space(COUNT_INSET);
        let (dot, _) = ui.allocate_exact_size(vec2(DOT_SIZE, DOT_SIZE), Sense::hover());
        let centre = dot.center();
        if filled {
            ui.painter()
                .circle_filled(centre, DOT_SIZE / 2.0, CONNECTED);
        } else {
            ui.painter()
                .circle_stroke(centre, DOT_SIZE / 2.0 - 1.0, Stroke::new(2.0, SOFT));
        }
        ui.label(
            RichText::new(words)
                .font(fonts::text(COUNT_SIZE))
                .color(SOFT),
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sections::MENU;

    use crate::update_words::Step;
    use eframe::egui::{Modifiers, PointerButton, Pos2, Shape};

    /// The menu in the smallest window there is, 1000 by 640.
    struct Menu {
        ctx: egui::Context,
        time: f64,
        view: SidebarView,
        words: Vec<(String, Rect)>,
        outcome: SidebarOutcome,
    }

    impl Menu {
        fn with(presence: Presence, line: &str, buttons: &[(&'static str, UiAction)]) -> Self {
            let ctx = egui::Context::default();
            crate::theme::install(&ctx);
            let steps = buttons
                .iter()
                .map(|(words, action)| Step {
                    words,
                    action: *action,
                    tint: crate::look::colors::SLATE,
                    lit: false,
                    enabled: true,
                })
                .collect();
            let view = SidebarView {
                section: Section::Decks,
                presence,
                update_available: false,
                attention: false,
                version: MenuView {
                    line: line.to_string(),
                    steps,
                },
            };
            let mut menu = Self {
                ctx,
                time: 0.0,
                view,
                words: Vec::new(),
                outcome: SidebarOutcome::default(),
            };
            menu.frame(Vec::new());
            menu.frame(Vec::new());
            menu
        }

        fn frame(&mut self, events: Vec<Event>) {
            self.time += 1.0 / 30.0;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 640.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let view = &self.view;
            let mut outcome = SidebarOutcome::default();
            let mut output = self.ctx.run_ui(input, |ui| outcome = show(ui, view));
            output.textures_delta.clear();
            self.outcome = outcome;
            self.words.clear();
            for clipped in output.shapes {
                if let Shape::Text(text) = clipped.shape {
                    let rect = text.visual_bounding_rect();
                    self.words.push((text.galley.text().to_owned(), rect));
                }
            }
        }

        fn at(&self, wanted: &str) -> Rect {
            self.words
                .iter()
                .find(|(text, _)| text == wanted)
                .unwrap_or_else(|| panic!("no {wanted:?} in {:?}", self.words))
                .1
        }

        /// The named words stand one under the other, all of them inside the window.
        fn assert_column(&self, names: &[&str]) {
            for pair in names.windows(2) {
                let (above, below) = (self.at(pair[0]), self.at(pair[1]));
                assert!(
                    above.bottom() < below.top(),
                    "{:?} {above:?} above {:?} {below:?}",
                    pair[0],
                    pair[1]
                );
            }
            let last = self.at(names[names.len() - 1]);
            assert!(last.bottom() <= 640.0 - 16.0, "{last:?}");
        }
    }

    fn key(key: KeyCode, pressed: bool) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn the_version_and_its_button_stand_between_the_count_and_quit() {
        let menu = Menu::with(
            Presence::Running(2),
            "Version 0.2.0 alpha",
            &[("Check for updates", UiAction::Check)],
        );
        menu.assert_column(&[
            "Settings",
            "2 devices connected",
            "Version 0.2.0 alpha",
            "Check for updates",
            "Quit",
        ]);
    }

    #[test]
    fn the_tallest_state_above_quit_still_fits_the_smallest_window() {
        let menu = Menu::with(
            Presence::Running(0),
            crate::update_words::CONFIRM_LINE,
            &[
                ("Cancel", UiAction::CancelInstall),
                ("Run installer", UiAction::RunInstaller),
            ],
        );
        menu.assert_column(&[
            "Settings",
            "No device connected",
            crate::update_words::CONFIRM_LINE,
            "Cancel",
            "Run installer",
            "Quit",
        ]);
    }

    #[test]
    fn while_the_host_is_not_up_the_version_stands_without_a_button() {
        for presence in [Presence::Starting, Presence::NotRunning] {
            let menu = Menu::with(
                presence,
                "Version 0.2.0 alpha",
                &[("Check for updates", UiAction::Check)],
            );
            menu.assert_column(&[
                "Settings",
                &count_words(presence),
                "Version 0.2.0 alpha",
                "Quit",
            ]);
            assert!(
                !menu
                    .words
                    .iter()
                    .any(|(text, _)| text == "Check for updates"),
                "{presence:?}"
            );
        }
    }

    #[test]
    fn a_press_on_the_button_above_quit_asks_for_its_step() {
        let mut menu = Menu::with(
            Presence::Running(0),
            "Version 0.2.0 alpha",
            &[("Check for updates", UiAction::Check)],
        );
        let at = menu.at("Check for updates").center();
        let press = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        menu.frame(vec![Event::PointerMoved(at)]);
        menu.frame(vec![press(true)]);
        menu.frame(vec![press(false)]);
        assert_eq!(menu.outcome.update, Some(UiAction::Check));
        assert!(!menu.outcome.quit);
    }

    #[test]
    fn tab_reaches_the_button_above_quit_before_quit() {
        let mut menu = Menu::with(
            Presence::Running(0),
            "Version 0.2.0 alpha",
            &[("Check for updates", UiAction::Check)],
        );
        // Four entries, then the button.
        for _ in 0..5 {
            menu.frame(vec![key(KeyCode::Tab, true)]);
            menu.frame(vec![key(KeyCode::Tab, false)]);
        }
        menu.frame(vec![key(KeyCode::Enter, true)]);
        menu.frame(vec![key(KeyCode::Enter, false)]);
        assert_eq!(menu.outcome.update, Some(UiAction::Check));
        // Shortcuts is the stop between the button and Quit.
        menu.frame(vec![key(KeyCode::Tab, true)]);
        menu.frame(vec![key(KeyCode::Tab, false)]);
        menu.frame(vec![key(KeyCode::Enter, true)]);
        menu.frame(vec![key(KeyCode::Enter, false)]);
        assert!(menu.outcome.shortcuts, "Shortcuts comes before Quit");
        menu.frame(vec![key(KeyCode::Tab, true)]);
        menu.frame(vec![key(KeyCode::Tab, false)]);
        menu.frame(vec![key(KeyCode::Enter, true)]);
        menu.frame(vec![key(KeyCode::Enter, false)]);
        assert!(menu.outcome.quit);
    }

    #[test]
    fn the_count_says_none_one_or_more_devices_connected() {
        assert_eq!(connected_line(0), "No device connected");
        assert_eq!(connected_line(1), "1 device connected");
        assert_eq!(connected_line(2), "2 devices connected");
        assert_eq!(connected_line(12), "12 devices connected");
    }

    #[test]
    fn the_dot_is_filled_only_when_a_device_is_connected() {
        assert!(!dot_is_filled(Presence::Running(0)));
        assert!(dot_is_filled(Presence::Running(1)));
        assert!(dot_is_filled(Presence::Running(3)));
        assert!(!dot_is_filled(Presence::Starting));
        assert!(!dot_is_filled(Presence::NotRunning));
    }

    #[test]
    fn the_count_says_starting_or_not_running_while_the_host_is_not_up() {
        assert_eq!(count_words(Presence::Starting), "Starting");
        assert_eq!(count_words(Presence::NotRunning), "Not running");
        assert_eq!(count_words(Presence::Running(2)), "2 devices connected");
    }

    #[test]
    fn an_entry_is_filled_when_chosen_and_outline_otherwise() {
        assert_eq!(picture_name(Section::Decks, true), "squares-four");
        assert_eq!(picture_name(Section::Decks, false), "squares-four:o");
        assert_eq!(picture_name(Section::Devices, true), "device-mobile");
        assert_eq!(picture_name(Section::Settings, true), "gear-six");
    }

    #[test]
    fn the_phone_pages_have_the_article_picture() {
        let pages = Section::from_id("extras").expect("known");
        assert_eq!(picture_name(pages, true), "article");
        assert_eq!(picture_name(pages, false), "article:o");
    }

    #[test]
    fn every_menu_entry_has_a_picture_that_the_picture_font_draws() {
        for section in MENU {
            for chosen in [true, false] {
                let name = picture_name(section, chosen);
                assert!(
                    crate::look::icons::glyph(name).is_some(),
                    "{name} has no picture"
                );
            }
        }
    }

    #[test]
    fn right_on_an_entry_goes_into_the_section_on_its_first_control() {
        let mut menu = Menu::with(Presence::Running(0), "Version 0.2.0 alpha", &[]);
        focus_entry(&menu.ctx, Section::Devices);
        menu.frame(Vec::new());
        let first = Id::unique("first-of-the-section");
        let ctx = menu.ctx.clone();
        let view = &menu.view;
        let mut picked = None;
        for events in [vec![key(KeyCode::ArrowRight, true)], Vec::new()] {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 640.0))),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let outcome = show(ui, view);
                picked = picked.or(outcome.picked.filter(|_| outcome.into));
                egui::CentralPanel::default().show(ui, |ui| {
                    let at = Rect::from_min_size(pos2(300.0, 100.0), vec2(80.0, 40.0));
                    ui.interact(at, first, Sense::click());
                });
            });
            output.textures_delta.clear();
        }
        assert_eq!(picked, Some(Section::Devices));
        assert_eq!(ctx.memory(|m| m.focused()), Some(first));
    }

    #[test]
    fn up_and_down_move_between_entries_and_stop_at_the_ends() {
        assert_eq!(moved(0, KeyCode::ArrowDown, 5), Some(1));
        assert_eq!(moved(4, KeyCode::ArrowDown, 5), Some(4));
        assert_eq!(moved(1, KeyCode::ArrowUp, 5), Some(0));
        assert_eq!(moved(0, KeyCode::ArrowUp, 5), Some(0));
        assert_eq!(moved(0, KeyCode::End, 5), Some(4));
        assert_eq!(moved(3, KeyCode::Home, 5), Some(0));
        // Right goes into the section instead, and left has nowhere to go.
        assert_eq!(moved(1, KeyCode::ArrowRight, 5), None);
        assert_eq!(moved(1, KeyCode::ArrowLeft, 5), None);
    }

    #[test]
    fn enter_and_space_open_an_entry_rather_than_moving_the_focus() {
        assert_eq!(moved(1, KeyCode::Enter, 5), None);
        assert_eq!(moved(1, KeyCode::Space, 5), None);
    }
}
