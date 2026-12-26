//! egui/eframe front end for DrawerDeck.
//!
//! The GUI only polls `std::sync::mpsc` channels and paints; all host work
//! happens on the background runtime thread owned by `HostRuntime`. Health
//! checks and the Linux fix run on their own threads through `ChecksCard`.
//!
//! `DeckApp` lives as long as the app does; a window only borrows it (`run.rs`),
//! so the host, the requests and the choices go on while there is none.
//!
//! This file owns the state and the layout choice. The cards are drawn by
//! `devices`, `extras`, `checks`, `notices` and `settings_section`.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use eframe::egui::{self, Key, ViewportCommand};

use crate::buttons::ButtonsView;
use crate::checks::ChecksCard;
use crate::device_model::{chats_read_on, now_unix_ms, power_controls_on, replaced_line};
use crate::devices::connect::{LinkCopy, PairingAction, PairingView, copied_note_active};
use crate::devices::request::{self, RequestView};
use crate::devices::zoom::{self, Zoom};
use crate::devices::{DeviceAction, DevicesState, RemovalState};
use crate::extras::ExtrasView;
use crate::helpers::{PairedDevice, QrMatrix, load_paired_devices, shown_request_name};
use crate::host::{HostEvent, HostInfo, HostRuntime, LaunchConfig, UiApproval};
use crate::look::colors::GROUND;
use crate::notices::Kind;
use crate::quit;
use crate::run::Shell;
use crate::sections::{self, Section};
use crate::settings_section::{SettingsAction, SettingsSection};
use crate::shortcuts;
use crate::shortcuts_sheet;
use crate::sidebar::{self, SidebarView};
use crate::switches::{self, Rights};
use crate::theme;
use crate::update_ui::UpdateUi;

const DEVICE_POLL_INTERVAL: Duration = Duration::from_secs(1);
const REMOVED_FEEDBACK_DURATION: Duration = Duration::from_secs(4);
/// Padding between the sidebar and the page, on every side.
pub(crate) const PAGE_MARGIN: i8 = 24;
/// The side margins of the page, beside the side menu.
pub(crate) const PAGE_MARGIN_SIDE: i8 = 28;

// Only one screen exists at a time, so the size gap costs nothing; boxing
// `HostInfo` would touch every match on `Screen::Running`.
#[allow(clippy::large_enum_variant)]
pub(crate) enum Screen {
    Starting,
    Running(HostInfo),
    Error { message: String },
}

pub struct DeckApp {
    pub(crate) launch: LaunchConfig,
    pub(crate) screen: Screen,
    pub(crate) host: Option<HostRuntime>,
    pub(crate) events_rx: Option<Receiver<HostEvent>>,
    pub(crate) approvals_rx: Option<Receiver<UiApproval>>,
    pub(crate) pending: VecDeque<UiApproval>,
    /// The request card on show and when it was first drawn.
    front_card: Option<(u64, Instant)>,
    pub(crate) browser_url: Option<String>,
    pub(crate) qr_cache: Option<(String, Result<QrMatrix, String>)>,
    pub(crate) devices: DevicesState,
    /// The Copy button pressed last, and when, for its inline "Copied" note.
    pub(crate) link_copied: Option<(LinkCopy, Instant)>,
    pub(crate) scroll_to_approval: bool,
    pub(crate) checks: ChecksCard,
    pub(crate) settings: SettingsSection,
    pub(crate) updates: UpdateUi,
    /// The window was hidden by its close button and its notice is not read yet.
    pub(crate) kept_running_due: bool,
    /// When the host was last asked to start; the starting words wait a moment first.
    pub(crate) starting_since: Instant,
    /// The panel that asks before Quit when devices are connected.
    pub(crate) quit_panel: quit::Panel,
    /// The list of shortcuts and gestures, over the window while it is open.
    pub(crate) shortcuts: shortcuts_sheet::Sheet,
    /// The section shown while the host runs. Starting and error screens ignore it.
    pub(crate) section: Section,
    /// The notices hidden with "Later" until the next start.
    pub(crate) notices_later: Vec<Kind>,
    /// Whether the window had the focus last frame; it checks again when it gets it.
    was_focused: bool,
    /// Your Decks: the decks, their buttons and the column beside them.
    pub(crate) buttons: ButtonsView,
    /// Left was pressed on this in a section: if nothing lies to its left, the
    /// keyboard goes back to the menu.
    left_from: Option<egui::Id>,
    pub(crate) extras: ExtrasView,
    pub(crate) removal: RemovalState,
    /// The pairing code shown large over the window.
    zoom: Zoom,
    /// Set by Quit so the window is allowed to close instead of minimising.
    pub(crate) quitting: bool,
    /// The window now opening is to start minimised; sent on its first frame.
    pub(crate) minimize_on_first_frame: bool,
    /// The icon beside the clock and what is kept from one window to the next.
    pub(crate) shell: Shell,
}

impl DeckApp {
    pub fn new(launch: LaunchConfig, shell: Shell) -> Self {
        let settings = SettingsSection::load(&launch.data_dir);
        let section = Section::from_id(settings.last_section()).unwrap_or(Section::Decks);
        let updates = UpdateUi::new(&launch.data_dir, settings.auto_update_check());
        let mut app = Self {
            launch,
            screen: Screen::Starting,
            host: None,
            events_rx: None,
            approvals_rx: None,
            pending: VecDeque::new(),
            front_card: None,
            browser_url: None,
            qr_cache: None,
            devices: DevicesState::default(),
            link_copied: None,
            scroll_to_approval: false,
            checks: ChecksCard::new(),
            settings,
            updates,
            kept_running_due: false,
            starting_since: Instant::now(),
            quit_panel: quit::Panel::default(),
            shortcuts: shortcuts_sheet::Sheet::default(),
            section,
            notices_later: Vec::new(),
            was_focused: true,
            buttons: ButtonsView::new(),
            left_from: None,
            extras: ExtrasView::default(),
            removal: RemovalState::default(),
            zoom: Zoom::default(),
            quitting: false,
            minimize_on_first_frame: false,
            shell,
        };
        app.buttons.restore_empty_decks(app.settings.empty_decks());
        app.buttons.restore_made(app.settings.buttons_made());
        app.restart_host();
        app
    }

    /// Stores which decks have no button, so that they are there after a restart.
    pub(crate) fn remember_decks(&mut self) {
        if let Some(empty) = self.buttons.empty_decks() {
            self.settings.remember_empty_decks(empty);
        }
        self.settings
            .remember_buttons_made(self.buttons.made_count());
    }

    /// Readies `ctx`, the context of a window that is opening.
    pub(crate) fn window_opened(&mut self, ctx: &egui::Context, minimized: bool) {
        // One look only: the stored theme is no longer offered.
        theme::install(ctx);
        crate::scroll::apply(ctx);
        self.minimize_on_first_frame = minimized;
        self.was_focused = true;
    }

    /// The window is gone. What was typed is stored as when its section is left,
    /// and what belonged to that window is dropped. Safe to call twice.
    pub(crate) fn window_closed(&mut self) {
        if let Some(handles) = self.host.as_ref().and_then(HostRuntime::macros) {
            self.buttons.leave(handles);
        }
        self.remember_decks();
        self.buttons.window_closed();
        if let Some(name) = self.settings.flush_name() {
            self.settings_renamed(&name);
        }
        self.zoom = Zoom::default();
        self.quit_panel.close();
        self.removal.pending = None;
        self.link_copied = None;
        // A request that still waits is new to the next window: Allow waits again.
        self.front_card = None;
        self.scroll_to_approval = !self.pending.is_empty();
    }

    /// Stores what is waiting and stops the host, for the end of the app.
    pub(crate) fn shutdown(&mut self) {
        self.shell.closing();
        self.window_closed();
        self.shutdown_host();
    }

    /// Refuse pending approvals (closing a dropped reply also denies), stop the
    /// host thread, and release the listener port.
    pub(crate) fn shutdown_host(&mut self) {
        for approval in self.pending.drain(..) {
            let _ = approval.reply.send(false);
        }
        self.events_rx = None;
        self.approvals_rx = None;
        if let Some(host) = self.host.take() {
            host.stop();
        }
    }

    /// Start a fresh host attempt with the same launch configuration. Config
    /// and macros files are re-read by the host thread, so Retry picks up
    /// edits such as a changed bind address.
    pub(crate) fn restart_host(&mut self) {
        self.shutdown_host();
        self.checks.on_host_restart();
        self.screen = Screen::Starting;
        self.starting_since = Instant::now();
        self.browser_url = None;
        self.qr_cache = None;
        self.devices = DevicesState::default();
        self.link_copied = None;
        self.scroll_to_approval = false;
        self.removal = RemovalState::default();
        self.extras = ExtrasView::default();

        let (events_tx, events_rx) = channel::<HostEvent>();
        let (approvals_tx, approvals_rx) = channel::<UiApproval>();
        match HostRuntime::spawn(self.launch.clone(), events_tx, approvals_tx) {
            Ok(host) => {
                self.events_rx = Some(events_rx);
                self.approvals_rx = Some(approvals_rx);
                if let Some(messenger) = self.shell.messenger() {
                    host.tell_through(Arc::new(messenger));
                }
                self.host = Some(host);
            }
            Err(message) => {
                self.screen = Screen::Error { message };
                self.shell.calls.failed = true;
            }
        }
    }

    /// One look at everything that goes on, with the window's context when there is a window.
    pub(crate) fn tick(&mut self, ctx: Option<&egui::Context>) {
        self.hear_tray();
        self.poll(ctx);
        self.tell_tray();
    }

    fn poll(&mut self, ctx: Option<&egui::Context>) {
        self.updates.poll();
        let mut events = Vec::new();
        if let Some(rx) = &self.events_rx {
            while let Ok(event) = rx.try_recv() {
                events.push(event);
            }
        }
        let had_events = !events.is_empty();
        for event in events {
            self.handle_event(event);
        }

        let mut approvals = Vec::new();
        if let Some(rx) = &self.approvals_rx {
            while let Ok(approval) = rx.try_recv() {
                approvals.push(approval);
            }
        }
        let had_approvals = !approvals.is_empty();
        let now = Instant::now();
        drop_expired(&mut self.pending, now);
        let mut arrived = false;
        for approval in approvals {
            if matches!(self.screen, Screen::Running(_)) && now < approval.deadline {
                if self.pending.is_empty() {
                    // Bring the request card into view even if the user had
                    // scrolled down to the link or paired devices.
                    self.scroll_to_approval = true;
                }
                self.pending.push_back(approval);
                arrived = true;
                self.shell.calls.request = true;
            } else {
                let _ = approval.reply.send(false);
            }
        }
        // A request must be seen wherever the window is: it goes to Devices, unless
        // something is typed or dragged there. Then the notice on the section says so.
        if arrived && self.section != Section::Devices && !ctx.is_some_and(section_busy) {
            self.show_section(Section::Devices);
        }
        if (had_events || had_approvals)
            && let Some(ctx) = ctx
        {
            ctx.request_repaint();
        }

        if matches!(self.screen, Screen::Running(_))
            && self.devices.refresh_at.is_some_and(|at| now >= at)
        {
            self.refresh_devices();
        }
        if matches!(self.screen, Screen::Running(_))
            && self
                .devices
                .last_loaded
                .is_none_or(|at| now.duration_since(at) >= DEVICE_POLL_INTERVAL)
        {
            self.refresh_devices();
        }
        if self
            .link_copied
            .is_some_and(|(_, at)| !copied_note_active(Some(at), now))
        {
            self.link_copied = None;
        }
        if self
            .removal
            .notice
            .as_ref()
            .is_some_and(|(_, at)| now.duration_since(*at) >= REMOVED_FEEDBACK_DURATION)
        {
            self.removal.notice = None;
        }
        if self
            .removal
            .pending
            .as_ref()
            .is_some_and(|id| !self.devices.devices.iter().any(|device| &device.id == id))
        {
            self.removal.pending = None;
        }

        // The checks are for the notices: with no window to show them, none are started.
        let info = match &self.screen {
            Screen::Running(info) if ctx.is_some() => Some(info),
            _ => None,
        };
        if self.checks.update(&self.shell.waker, info, now) {
            self.restart_host();
        }
        // The notices are checked again when the window gets the focus.
        let Some(ctx) = ctx else {
            return;
        };
        let focused = ctx.input(|input| input.focused);
        if focused && !self.was_focused {
            self.checks.schedule_now();
        }
        self.was_focused = focused;
    }

    fn handle_event(&mut self, event: HostEvent) {
        match event {
            HostEvent::Ready(info) => {
                self.browser_url = info.initial_browser_url.clone();
                self.screen = Screen::Running(info);
                self.devices = DevicesState::default();
                self.refresh_devices();
                self.checks.schedule_now();
            }
            HostEvent::PairingCode { browser_url } => {
                if matches!(self.screen, Screen::Running(_)) {
                    self.browser_url = browser_url;
                }
            }
            HostEvent::Addresses(addresses) => {
                if let Screen::Running(info) = &mut self.screen {
                    info.addresses = addresses;
                }
            }
            HostEvent::Fatal(message) => {
                if !matches!(self.screen, Screen::Error { .. }) {
                    for approval in self.pending.drain(..) {
                        let _ = approval.reply.send(false);
                    }
                    self.browser_url = None;
                    self.qr_cache = None;
                    self.screen = Screen::Error { message };
                    self.shell.calls.failed = true;
                }
            }
        }
    }

    /// OK on the notice that closing only hides the window: it is not shown again.
    pub(crate) fn mark_kept_running_read(&mut self) {
        self.kept_running_due = false;
        self.settings.mark_kept_running_told();
    }

    /// Shows `section` and remembers it for the next start.
    pub(crate) fn select_section(&mut self, section: Section) {
        self.show_section(section);
        self.settings.remember_section(section.id());
    }

    /// Shows `section` for now. A section that has something to keep (Your
    /// Decks) is left the same way as by a press on its entry. A request
    /// that brings the window to Devices uses this too, and is not remembered.
    pub(crate) fn show_section(&mut self, section: Section) {
        if self.section == Section::Decks
            && section != Section::Decks
            && let Some(handles) = self.host.as_ref().and_then(HostRuntime::macros)
        {
            self.buttons.leave(handles);
            self.remember_decks();
        }
        if self.section != Section::Decks && section == Section::Decks {
            self.buttons.opened();
        }
        self.section = section;
    }

    pub(crate) fn request_quit(&mut self, ctx: &egui::Context) {
        self.quitting = true;
        self.shell.closing();
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    /// Quit from the menu or Ctrl+Q: at once with no device connected, otherwise the
    /// panel asks first (`quit.rs`).
    pub(crate) fn quit_pressed(&mut self, ctx: &egui::Context) {
        let timers = self.running_timer_lines();
        match quit::step(self.connected_device_count(), timers.len()) {
            quit::Step::Now => self.request_quit(ctx),
            quit::Step::Ask => self.quit_panel.ask(),
        }
    }

    /// The running timers, each named for the question at Quit.
    fn running_timer_lines(&self) -> Vec<String> {
        self.host.as_ref().map_or_else(Vec::new, |host| {
            host.running_timers()
                .iter()
                .map(|(name, left)| quit::timer_line(name, *left))
                .collect()
        })
    }

    /// The host state the menu's count shows.
    fn presence(&self) -> sidebar::Presence {
        match &self.screen {
            Screen::Starting => sidebar::Presence::Starting,
            Screen::Error { .. } => sidebar::Presence::NotRunning,
            Screen::Running(_) => sidebar::Presence::Running(self.connected_device_count()),
        }
    }

    fn remove_device(&mut self, device_id: &str) {
        let name = self
            .devices
            .devices
            .iter()
            .find(|device| device.id == device_id)
            .map(|device| device.shown.clone())
            .unwrap_or_else(|| "this phone".to_string());
        self.removal.pending = None;
        let result = match &self.host {
            Some(host) => host.revoke_device(device_id),
            None => Err("DrawerDeck is not running.".to_string()),
        };
        match result {
            Ok(_) => {
                self.removal.row_removed(&name, Instant::now());
                self.refresh_devices();
            }
            Err(error) => {
                self.removal
                    .row_failed(format!("Couldn't remove {name}: {error}"));
            }
        }
    }

    /// Makes every phone match the two switches of Settings: the power buttons and
    /// the AI chats. The power switch is decided once, at the first start with this
    /// version, from the phones' rights. A phone that cannot be changed is named on
    /// the Settings line. Both rights of one phone are set together, so its
    /// connection is closed once.
    pub(crate) fn settle_rights(&mut self) {
        if !matches!(self.screen, Screen::Running(_)) || self.devices.error.is_some() {
            return;
        }
        let Some(host) = &self.host else {
            return;
        };
        let phones: Vec<(String, Rights)> = self
            .devices
            .devices
            .iter()
            .map(|device| {
                let rights = Rights {
                    power: power_controls_on(device),
                    chats: chats_read_on(device),
                };
                (device.id.clone(), rights)
            })
            .collect();
        let borrowed: Vec<switches::Phone<'_>> = phones
            .iter()
            .map(|(id, rights)| (id.as_str(), *rights))
            .collect();
        if self.settings.power_buttons().is_none() {
            let on = switches::first_start(&borrowed);
            if self.settings.decide_power_buttons(on).is_err() {
                return;
            }
        }
        let wanted = Rights {
            power: self.settings.power_buttons() == Some(true),
            chats: self.settings.ai_chats(),
        };
        let settled = switches::settle(&borrowed, wanted, |id, set| {
            host.set_rights(id, set).map(|_| ())
        });
        match settled {
            // Every phone matches the switches again, so the line about them goes.
            Ok(()) => self.settings.set_rights_note(None),
            Err(refused) => {
                let name = self
                    .devices
                    .devices
                    .iter()
                    .find(|device| device.id == refused.id)
                    .map(|device| device.shown.clone())
                    .unwrap_or_else(|| "a phone".to_string());
                self.settings.set_rights_note(Some(format!(
                    "Couldn't change {} for {name}. {}",
                    switches::describe(&refused.set),
                    refused.error
                )));
            }
        }
    }

    /// Acts on what Settings asked for besides saving.
    pub(crate) fn settings_action(&mut self, ctx: &egui::Context, action: SettingsAction) {
        match action {
            SettingsAction::Rights => self.settle_rights(),
            SettingsAction::Allow => self.checks.allow_permission(&self.shell.waker),
            SettingsAction::Update(action) => self.update_action(ctx, action),
            SettingsAction::Renamed(name) => self.settings_renamed(&name),
        }
    }

    /// The pairing code carries the PC's new name from now on.
    fn settings_renamed(&mut self, name: &str) {
        if let Some(host) = &self.host
            && let Err(error) = host.set_pairing_name(name)
        {
            self.settings
                .set_note(format!("Couldn't update the pairing code. {error}"));
        }
    }

    fn refresh_devices(&mut self) {
        let data_dir = match &self.screen {
            Screen::Running(info) => PathBuf::from(&info.data_dir),
            _ => return,
        };
        let now = Instant::now();
        match load_paired_devices(&data_dir) {
            Ok(list) => {
                self.devices.devices = list;
                self.devices.error = None;
            }
            Err(error) => {
                self.devices.error = Some(error);
            }
        }
        self.devices.last_loaded = Some(now);
        self.devices.refresh_at = None;
        self.settle_rights();
    }

    fn respond_approval(&mut self, approve: bool) {
        if let Some(approval) = self.pending.pop_front() {
            let sent = approval.reply.send(approve).is_ok();
            if approve && sent {
                // The device is persisted right after approval; re-read soon so
                // the paired list reflects it without waiting a full second.
                self.devices.refresh_at = Some(Instant::now() + Duration::from_millis(300));
            }
        }
    }

    pub(crate) fn ensure_qr(&mut self) {
        let link = self.browser_link().map(str::to_string);
        self.qr_cache = refreshed_matrix(self.qr_cache.take(), link.as_deref());
    }

    /// The pairing link the QR encodes: the `https://` browser link, when browsers
    /// are allowed and the host advertises one.
    pub(crate) fn browser_link(&self) -> Option<&str> {
        self.browser_url.as_deref()
    }

    /// The pairing card's view of the current code. `ensure_qr` runs first every
    /// frame, so the cache always matches the current link.
    pub(crate) fn pairing_view(&self) -> PairingView<'_> {
        let pairing_link = self.browser_link();
        let code = cached_code(pairing_link, self.qr_cache.as_ref());
        PairingView {
            code,
            pairing_link,
            copied: self.copied_link(Instant::now()),
        }
    }

    /// Which link's Copy note is due at `now`.
    pub(crate) fn copied_link(&self, now: Instant) -> Option<LinkCopy> {
        self.link_copied
            .filter(|(_, at)| copied_note_active(Some(*at), now))
            .map(|(link, _)| link)
    }

    /// Applies a press on the card: shows the code large, or copies the link and
    /// starts its note.
    pub(crate) fn pairing_action(&mut self, ctx: &egui::Context, action: PairingAction) {
        match action {
            PairingAction::Enlarge => self.zoom.open(),
            PairingAction::Copy(link) => {
                let text = match link {
                    LinkCopy::Pairing => self.browser_link().map(str::to_string),
                };
                if let Some(text) = text {
                    ctx.copy_text(text);
                    self.link_copied = Some((link, Instant::now()));
                }
            }
        }
    }

    /// Draws the pairing request for the front request, if one is waiting, and
    /// applies the decision.
    pub(crate) fn approval_slot(&mut self, ui: &mut egui::Ui) {
        let decision = front_request(
            ui,
            &self.pending,
            &self.devices.devices,
            &mut self.front_card,
            &mut self.scroll_to_approval,
            Instant::now(),
        );
        if let Some(decision) = decision {
            self.respond_approval(decision);
        }
    }

    pub(crate) fn apply_device_action(&mut self, action: DeviceAction) {
        match action {
            DeviceAction::None => {}
            DeviceAction::Ask(id) => self.removal.ask_row(id),
            DeviceAction::Cancel => self.removal.cancel_row(),
            DeviceAction::Remove(id) => self.remove_device(&id),
        }
    }

    /// The devices with a connection open now, as (id, name) with the name Devices shows. A device whose name is not
    /// loaded yet is shown as "Device", so the menu counts the same devices as the side menu.
    pub(crate) fn connected_devices(&self) -> Vec<(String, String)> {
        #[cfg(debug_assertions)]
        if let Some(count) = fake_connected_count() {
            return (1..=count)
                .map(|number| (format!("fake-{number}"), format!("Fake device {number}")))
                .collect();
        }
        let Some(host) = &self.host else {
            return Vec::new();
        };
        host.connected_device_ids()
            .into_iter()
            .map(|id| {
                let name = self
                    .devices
                    .devices
                    .iter()
                    .find(|device| device.id == id)
                    .map_or_else(|| "Device".to_string(), |device| device.shown.clone());
                (id, name)
            })
            .collect()
    }

    /// The devices with a connection open now, as the side menu counts them.
    pub(crate) fn connected_device_count(&self) -> usize {
        #[cfg(debug_assertions)]
        if let Some(count) = fake_connected_count() {
            return count;
        }
        self.host
            .as_ref()
            .map_or(0, |host| host.connected_device_ids().len())
    }

    /// Test-only, debug builds: `OPEN_DECK_SCREEN_FAKE` shows the starting page
    /// (`starting`) or the not-running page (`taken`: the place is in use, `other`:
    /// any other reason) whatever the host does, so both pages can be looked at.
    #[cfg(debug_assertions)]
    fn force_screen_fake(&mut self) {
        let Ok(name) = std::env::var("OPEN_DECK_SCREEN_FAKE") else {
            return;
        };
        match name.trim() {
            "starting" => self.screen = Screen::Starting,
            "taken" => {
                self.screen = Screen::Error {
                    message:
                        "Couldn't listen on 127.0.0.1:47653: Address already in use (os error 98)"
                            .to_string(),
                };
            }
            "other" => {
                self.screen = Screen::Error {
                    message: "Couldn't listen on 0.0.0.0:80: Permission denied (os error 13)"
                        .to_string(),
                };
            }
            _ => {}
        }
    }

    /// The large code stays only while Devices shows it and no device is asking.
    fn settle_zoom(&mut self) {
        let on_devices =
            matches!(self.screen, Screen::Running(_)) && self.section == Section::Devices;
        self.zoom.settle(on_devices, !self.pending.is_empty());
    }

    /// Draws one frame of the window.
    pub(crate) fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        #[cfg(debug_assertions)]
        self.force_screen_fake();
        if std::mem::take(&mut self.minimize_on_first_frame) {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
        if let Some(section) = sections::take_shortcut(&ctx) {
            self.select_section(section);
        }
        if shortcuts::take_quit(&ctx) {
            self.quit_pressed(&ctx);
        }
        let blocked = self.shortcuts_blocked(&ctx);
        shortcuts_sheet::take_keys(&ctx, &mut self.shortcuts, blocked);
        self.ensure_qr();
        self.left_to_menu(&ctx);
        self.show_window(ui, &ctx);
        shortcuts_sheet::show(&ctx, &mut self.shortcuts);
    }

    /// Whether ? and F1 wait: a field has the keyboard, keys are recorded, or a
    /// question, a window, the large code, the Quit panel or a way is open.
    fn shortcuts_blocked(&self, ctx: &egui::Context) -> bool {
        ctx.text_edit_focused()
            || self.buttons.blocked
            || self.buttons.window.is_some()
            || self.buttons.way.is_some()
            || self.quit_panel.is_open()
            || self.zoom.is_open()
            || !self.pending.is_empty()
    }

    /// Left from the first column of a section goes back to the menu. Your Decks
    /// says itself where its first column is; on the other sections egui moves to
    /// what lies to the left, and when nothing does, the menu takes the keyboard.
    fn left_to_menu(&mut self, ctx: &egui::Context) {
        let focused = ctx.memory(|memory| memory.focused());
        if let Some(from) = self.left_from.take()
            && focused.is_some_and(|now| now == from || sidebar::holds(now))
        {
            sidebar::focus_entry(ctx, self.section);
        }
        let left = ctx.input(|i| i.modifiers.is_none() && i.key_pressed(Key::ArrowLeft));
        if left
            && self.section != Section::Decks
            && !self.quit_panel.is_open()
            && !self.zoom.is_open()
            && !ctx.text_edit_focused()
            && let Some(from) = focused.filter(|id| !sidebar::holds(*id))
        {
            self.left_from = Some(from);
            ctx.request_repaint();
        }
    }

    /// The window: the sidebar on the left, the page beside it.
    fn show_window(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.settle_zoom();
        zoom::take_keys(ctx, &mut self.zoom);
        let outcome = {
            let view = SidebarView {
                section: self.section,
                presence: self.presence(),
                update_available: self.updates.model.update_dot(),
                attention: self.section != Section::Devices && !self.pending.is_empty(),
                version: self.updates.menu(),
            };
            sidebar::show(ui, &view)
        };
        if let Some(section) = outcome.picked {
            self.select_section(section);
            if outcome.into && section == Section::Decks {
                self.buttons.keyboard.to_chosen = true;
            }
        }
        if let Some(action) = outcome.update {
            self.update_action(ctx, action);
        }
        if outcome.shortcuts {
            self.shortcuts.open(ctx);
        }
        if outcome.quit {
            self.quit_pressed(ctx);
        }
        let quit_lines = quit::lines(self.connected_device_count(), &self.running_timer_lines());
        if let Some(anchor) = outcome.quit_rect
            && quit::show(ctx, anchor, &mut self.quit_panel, &quit_lines)
                == Some(quit::Choice::Quit)
        {
            self.request_quit(ctx);
        }
        let page_frame = egui::Frame::NONE.fill(GROUND).inner_margin(egui::Margin {
            left: PAGE_MARGIN_SIDE,
            right: PAGE_MARGIN_SIDE,
            top: PAGE_MARGIN,
            bottom: PAGE_MARGIN,
        });
        egui::CentralPanel::default()
            .frame(page_frame)
            .show(ui, |ui| {
                self.render_content(ui, ctx);
            });
        // Over everything, after the code of this frame is made.
        self.settle_zoom();
        let code = cached_code(self.browser_url.as_deref(), self.qr_cache.as_ref());
        zoom::show(ctx, &mut self.zoom, code);
    }
}

impl Drop for DeckApp {
    fn drop(&mut self) {
        self.shutdown_host();
    }
}

/// How long Allow stays off after a request takes the card, so that a click
/// aimed at the card before it cannot approve this one.
const APPROVE_DELAY: Duration = Duration::from_secs(1);

/// Draws the card for the first waiting request and returns the button pressed
/// on it. `drawn` holds the request on show and when it was first drawn.
fn front_request(
    ui: &mut egui::Ui,
    pending: &VecDeque<UiApproval>,
    paired: &[PairedDevice],
    drawn: &mut Option<(u64, Instant)>,
    scroll_to_approval: &mut bool,
    now: Instant,
) -> Option<bool> {
    let front = pending.front()?;
    let since = match *drawn {
        Some((id, since)) if id == front.id => since,
        _ => now,
    };
    *drawn = Some((front.id, since));
    let wait = APPROVE_DELAY.saturating_sub(now.duration_since(since));
    if !wait.is_zero() {
        ui.ctx().request_repaint_after(wait);
    }
    let unix_now = now_unix_ms();
    let display = RequestView {
        device_name: shown_request_name(&front.device_name, paired),
        browser: front.browser,
        replaces: front
            .replaces
            .as_ref()
            .map(|(name, seen)| replaced_line(&shown_request_name(name, paired), *seen, unix_now)),
    };
    let more_waiting = pending.len().saturating_sub(1);
    let opened_for = now.duration_since(since).as_secs_f32();
    // Its own ids for each request: a press on one card and a release on the
    // next is then no click.
    ui.push_id(front.id, |ui| {
        let ready = wait.is_zero();
        request::approval(
            ui,
            &display,
            more_waiting,
            ready,
            opened_for,
            scroll_to_approval,
        )
    })
    .inner
}

/// Whether something is typed or dragged in the window, so that the window stays where it is.
/// Test-only, debug builds: `OPEN_DECK_DEVICES_FAKE` pretends this many devices are connected. With
/// `OPEN_DECK_DEVICES_FAKE_FILE` the count is read from that file at every look, so a check can change it while the
/// app runs (a missing or unreadable file counts none).
#[cfg(debug_assertions)]
fn fake_connected_count() -> Option<usize> {
    if let Some(path) = std::env::var_os("OPEN_DECK_DEVICES_FAKE_FILE") {
        let count = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| text.trim().parse::<usize>().ok())
            .unwrap_or(0);
        return Some(count);
    }
    std::env::var("OPEN_DECK_DEVICES_FAKE")
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
}

fn section_busy(ctx: &egui::Context) -> bool {
    ctx.egui_wants_keyboard_input() || ctx.dragged_id().is_some()
}

/// Drops requests the server no longer waits for, and those whose device has left.
fn drop_expired(pending: &mut VecDeque<UiApproval>, now: Instant) {
    pending.retain(|approval| now < approval.deadline && !approval.departed.has_left());
}

/// Refreshes a cached QR matrix when its link changed; `None` when there is no link.
fn refreshed_matrix(
    cache: Option<(String, Result<QrMatrix, String>)>,
    uri: Option<&str>,
) -> Option<(String, Result<QrMatrix, String>)> {
    let uri = uri?;
    match cache {
        Some((cached, matrix)) if cached == uri => Some((cached, matrix)),
        _ => Some((uri.to_string(), QrMatrix::from_uri(uri))),
    }
}

/// The link and its matrix when the cache holds the current link.
fn cached_code<'a>(
    uri: Option<&'a str>,
    cache: Option<&'a (String, Result<QrMatrix, String>)>,
) -> Option<(&'a str, &'a Result<QrMatrix, String>)> {
    let uri = uri?;
    let (cached, matrix) = cache?;
    (cached.as_str() == uri).then_some((uri, matrix))
}

#[cfg(test)]
mod tests {
    use super::*;
    use deck_host::pairing::DepartureFlag;
    use egui::{Event, Modifiers, PointerButton, Pos2, Shape, vec2};

    fn card(id: u64, name: &str, deadline: Instant) -> (UiApproval, Receiver<bool>) {
        let (reply, answer) = std::sync::mpsc::sync_channel(1);
        let approval = UiApproval {
            id,
            device_name: name.to_string(),
            browser: true,
            replaces: None,
            deadline,
            departed: DepartureFlag::default(),
            reply,
        };
        (approval, answer)
    }

    /// The real request card in a window without a screen, on a made-up clock.
    struct Window {
        ctx: egui::Context,
        pending: VecDeque<UiApproval>,
        drawn: Option<(u64, Instant)>,
        start: Instant,
        shapes: Vec<Shape>,
    }

    impl Window {
        fn with(names: &[&str]) -> Self {
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let start = Instant::now();
            let later = start + Duration::from_secs(60);
            let pending = (0..)
                .zip(names)
                .map(|(id, name)| card(id, name, later).0)
                .collect();
            Self {
                ctx,
                pending,
                drawn: None,
                start,
                shapes: Vec::new(),
            }
        }

        /// Draws one frame `millis` after the start.
        fn frame(&mut self, millis: u64, events: Vec<Event>) -> Option<bool> {
            let now = self.start + Duration::from_millis(millis);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(480.0, 900.0))),
                time: Some(millis as f64 / 1000.0),
                events,
                ..Default::default()
            };
            let mut decision = None;
            let mut output = self.ctx.run_ui(input, |ui| {
                let mut scroll = false;
                let pressed =
                    front_request(ui, &self.pending, &[], &mut self.drawn, &mut scroll, now);
                decision = decision.or(pressed);
            });
            // Nothing is painted, so the textures are dropped on purpose.
            output.textures_delta.clear();
            self.shapes = output.shapes.into_iter().map(|s| s.shape).collect();
            decision
        }

        /// Where the last frame painted `label`.
        fn find(&self, label: &str) -> Pos2 {
            fn search(shape: &Shape, label: &str) -> Option<Pos2> {
                match shape {
                    Shape::Text(text) if text.galley.text() == label => {
                        Some(text.visual_bounding_rect().center())
                    }
                    Shape::Vec(shapes) => shapes.iter().find_map(|shape| search(shape, label)),
                    _ => None,
                }
            }
            let found = self.shapes.iter().find_map(|shape| search(shape, label));
            found.unwrap_or_else(|| panic!("no {label:?} on the card"))
        }

        fn click(&mut self, millis: u64, at: Pos2) -> Option<bool> {
            self.frame(
                millis,
                vec![Event::PointerMoved(at), button(at, true), button(at, false)],
            )
        }

        /// The first request runs out or is answered and the next takes its place.
        fn next_request(&mut self) {
            self.pending.pop_front();
        }
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    /// A window showing request A long enough for both buttons to work.
    fn showing_first_of_two() -> Window {
        let mut window = Window::with(&["A", "B"]);
        window.frame(0, Vec::new());
        window.frame(2000, Vec::new());
        window
    }

    #[test]
    fn approve_waits_a_second_on_a_new_card() {
        let mut window = Window::with(&["A"]);
        window.frame(0, Vec::new());
        let approve = window.find("Allow");
        assert_eq!(window.click(100, approve), None);
        assert_eq!(window.click(999, approve), None);
        // egui judges a click by the frame before it, so Allow has to have
        // been drawn ready: the repaint asked for at the end of the wait.
        window.frame(1000, Vec::new());
        assert_eq!(window.click(1001, approve), Some(true));
    }

    #[test]
    fn deny_works_at_once() {
        let mut window = Window::with(&["A"]);
        window.frame(0, Vec::new());
        let deny = window.find("Refuse");
        assert_eq!(window.click(10, deny), Some(false));
    }

    #[test]
    fn a_card_that_moves_up_waits_again() {
        let mut window = showing_first_of_two();
        let approve = window.find("Allow");
        assert_eq!(window.click(2000, approve), Some(true));
        window.next_request();
        window.frame(2016, Vec::new());
        assert_eq!(window.click(2100, approve), None);
        window.frame(3016, Vec::new());
        assert_eq!(window.click(3017, approve), Some(true));
    }

    #[test]
    fn a_click_in_the_first_frame_of_the_next_card_does_nothing() {
        for label in ["Allow", "Refuse"] {
            let mut window = showing_first_of_two();
            let aimed = window.find(label);
            window.next_request();
            assert_eq!(window.click(2016, aimed), None, "{label}");
        }
    }

    #[test]
    fn a_press_on_one_card_released_on_the_next_does_nothing() {
        for label in ["Allow", "Refuse"] {
            let mut window = showing_first_of_two();
            let aimed = window.find(label);
            let press = vec![Event::PointerMoved(aimed), button(aimed, true)];
            assert_eq!(window.frame(2000, press), None);
            window.next_request();
            assert_eq!(
                window.frame(2016, vec![button(aimed, false)]),
                None,
                "{label}"
            );
        }
    }

    #[test]
    fn a_card_whose_device_left_is_dropped_before_its_deadline() {
        let now = Instant::now();
        let (leaving, _leaving_answer) = card(0, "leaving", now + Duration::from_secs(60));
        let (staying, _staying_answer) = card(1, "staying", now + Duration::from_secs(60));
        let departed = leaving.departed.clone();
        let mut pending = VecDeque::from([leaving, staying]);

        departed.set_left();
        drop_expired(&mut pending, now);

        let names: Vec<_> = pending.iter().map(|a| a.device_name.as_str()).collect();
        assert_eq!(names, ["staying"]);
    }

    #[test]
    fn a_click_on_the_place_of_a_card_taken_back_does_not_allow_the_next() {
        let mut window = showing_first_of_two();
        let aimed = window.find("Allow");
        window
            .pending
            .front()
            .expect("first card")
            .departed
            .set_left();
        drop_expired(
            &mut window.pending,
            window.start + Duration::from_millis(2010),
        );
        assert_eq!(
            window.pending.front().expect("second card").device_name,
            "B"
        );

        assert_eq!(window.click(2016, aimed), None, "B has just come up");
        window.frame(3016, Vec::new());
        assert_eq!(window.click(3017, aimed), Some(true));
    }

    #[test]
    fn expired_request_cards_are_dropped_and_valid_ones_stay() {
        let now = Instant::now();
        let (old, old_answer) = card(0, "old", now - Duration::from_secs(1));
        let (live, _live_answer) = card(1, "live", now + Duration::from_secs(1));
        let (due, due_answer) = card(2, "due now", now);
        let (later, _later_answer) = card(3, "later", now + Duration::from_secs(60));
        let mut pending = VecDeque::from([old, live, due, later]);

        drop_expired(&mut pending, now);

        let names: Vec<_> = pending.iter().map(|a| a.device_name.as_str()).collect();
        assert_eq!(names, ["live", "later"]);
        // A dropped card is never answered with yes: its reply channel just closes.
        assert!(old_answer.recv().is_err());
        assert!(due_answer.recv().is_err());
    }
}
