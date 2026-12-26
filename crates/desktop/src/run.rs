//! The app's life around its window. `DeckApp` and the host live for the whole run;
//! the window borrows them, closes, and a new one opens in the same process. With no
//! window this waits for the icon beside the clock, for a device or for a failure.
//! `background.rs` decides what happens; this carries it out.

use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use deck_host::tray::{self, Signal, Tray};
use eframe::egui::{self, Pos2, Vec2, ViewportCommand};

use crate::app::DeckApp;
use crate::background::{
    self, Calls, Close, Next, Raise, TrayState, TrayWatch, after_window, asked_for, close_step,
    raise_step,
};
use crate::host::LaunchConfig;
use crate::look::colors::GROUND;
use crate::sections::Section;
use crate::theme;

/// How often the host's events are read while there is no window, and how often
/// the window draws again by itself.
const HIDDEN_TICK: Duration = Duration::from_millis(250);
const REPAINT_INTERVAL: Duration = Duration::from_millis(150);
const WINDOW_SIZE: Vec2 = Vec2::new(1200.0, 760.0);
const WINDOW_MIN_SIZE: Vec2 = Vec2::new(1000.0, 640.0);

/// Wakes the window that is open now, if one is. Threads keep this instead of a
/// window's context, which ends with its window.
#[derive(Clone, Default)]
pub struct Waker(Arc<Mutex<Option<egui::Context>>>);

impl Waker {
    fn window(&self, window: Option<egui::Context>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = window;
    }

    pub fn wake(&self) {
        if let Some(window) = &*self.0.lock().unwrap_or_else(PoisonError::into_inner) {
            window.request_repaint();
        }
    }
}

/// Where a window was, so that the next one opens there.
#[derive(Debug, Clone, Copy, Default)]
struct Place {
    size: Option<Vec2>,
    /// Not told by every window system (Wayland).
    position: Option<Pos2>,
    maximized: bool,
}

/// What `DeckApp` keeps for its life around the window.
pub struct Shell {
    pub(crate) waker: Waker,
    tray: Option<Tray>,
    signals: Receiver<Signal>,
    /// Devices the icon's menu asked to disconnect, not yet ended.
    disconnects: Vec<String>,
    watch: TrayWatch,
    /// What has been asked for and not acted on yet.
    pub(crate) calls: Calls,
    /// Where a window can be neither restored nor focused.
    wayland: bool,
    opened_at: Instant,
    /// The window on screen is closing so that only the icon stays.
    to_tray: bool,
    /// The window on screen is closing so that a new one takes its place.
    reopening: bool,
    place: Place,
}

impl Shell {
    fn tray_state(&self) -> TrayState {
        self.watch.state(Instant::now())
    }

    /// Whether the icon stands beside the clock now.
    /// How the system's messages are sent through the icon, when there is one.
    pub(crate) fn messenger(&self) -> Option<tray::Messenger> {
        self.tray.as_ref().map(Tray::messenger)
    }

    pub(crate) fn tray_ready(&self) -> bool {
        self.tray_state() == TrayState::Ready
    }

    fn take(&mut self, signal: Signal) {
        match signal {
            Signal::Open => self.calls.open = true,
            Signal::Quit => self.calls.quit = true,
            Signal::Available(ready) => self.watch.heard(ready, Instant::now()),
            Signal::Devices => {
                self.calls.open = true;
                self.calls.devices = true;
            }
            Signal::Disconnect(device_id) => self.disconnects.push(device_id),
        }
    }

    fn take_signals(&mut self) {
        while let Ok(signal) = self.signals.try_recv() {
            self.take(signal);
        }
    }

    /// The devices the icon's menu asked to disconnect and that are not ended yet. Works with or without a window.
    pub(crate) fn take_disconnects(&mut self) -> Vec<String> {
        std::mem::take(&mut self.disconnects)
    }

    /// Brings the window that is opening to the front, where the desktop would not.
    fn raise_window(&self) {
        if let Some(tray) = &self.tray {
            tray.raise_window();
        }
    }

    /// Gives the app's name on the session bus back, before a new copy is started.
    pub(crate) fn release_name(&self) {
        if let Some(tray) = &self.tray {
            tray.release_name();
        }
    }

    pub(crate) fn claim_name(&self) {
        if let Some(tray) = &self.tray {
            tray.claim_name();
        }
    }

    /// The app is ending: a second start now has to run by itself.
    pub(crate) fn closing(&self) {
        if let Some(tray) = &self.tray {
            tray.closing();
        }
    }
}

/// The window system that the windows will use, as winit picks it.
fn on_wayland() -> bool {
    cfg!(not(windows))
        && ["WAYLAND_DISPLAY", "WAYLAND_SOCKET"]
            .iter()
            .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
}

/// Runs the app until it is quit. `Ok` at once when another copy with the same
/// data folder is running: that one has been asked for its window.
pub fn run(launch: LaunchConfig) -> Result<(), String> {
    let waker = Waker::default();
    let (sender, signals) = channel();
    let wake = waker.clone();
    let started = tray::start(
        tray::Config {
            data_dir: launch.data_dir.clone(),
            icon_rgba: theme::BRAND_MARK_RGBA.to_vec(),
            icon_side: theme::BRAND_MARK_SIZE,
            // A second start with the PC brings no window up.
            open_other: !launch.minimized,
        },
        Box::new(move |signal| {
            let _ = sender.send(signal);
            wake.wake();
        }),
    );
    let (tray, watch) = match started {
        tray::Start::AlreadyRunning => {
            tracing::info!("DrawerDeck is running already");
            return Ok(());
        }
        tray::Start::Running(tray) => {
            let watch = TrayWatch::new(tray.available(), Instant::now());
            (Some(tray), watch)
        }
        tray::Start::NoBus => (None, TrayWatch::none()),
    };
    let asked_minimized = launch.minimized;
    let mut app = DeckApp::new(
        launch,
        Shell {
            waker,
            tray,
            signals,
            disconnects: Vec::new(),
            watch,
            calls: Calls::default(),
            wayland: on_wayland(),
            opened_at: Instant::now(),
            to_tray: false,
            reopening: false,
            place: Place::default(),
        },
    );
    let mut next = background::start_step(asked_minimized, app.shell.tray_state());
    let mut had_window = false;
    loop {
        next = match next {
            Next::Quit => break,
            Next::Hidden => wait_hidden(&mut app, asked_minimized && !had_window),
            opening => match open_window(&mut app, opening == Next::Minimized) {
                Ok(after) => {
                    had_window = true;
                    after
                }
                Err(error) => {
                    tracing::error!(%error, "could not open the DrawerDeck window");
                    // A window system that has restarted takes no new window from this
                    // process: a new copy takes over.
                    if had_window && start_again(&mut app) {
                        break;
                    }
                    app.shutdown();
                    return Err(error);
                }
            },
        };
    }
    app.shutdown();
    Ok(())
}

/// Waits without a window until something calls for one, or for the end.
fn wait_hidden(app: &mut DeckApp, still_starting: bool) -> Next {
    loop {
        match app.shell.signals.recv_timeout(HIDDEN_TICK) {
            Ok(signal) => app.shell.take(signal),
            Err(RecvTimeoutError::Timeout) => {}
            // No icon, so no signals: the wait is only for the host.
            Err(RecvTimeoutError::Disconnected) => std::thread::sleep(HIDDEN_TICK),
        }
        app.tick(None);
        let next = background::hidden_step(app.shell.calls, app.shell.tray_state(), still_starting);
        if next != Next::Hidden {
            return next;
        }
    }
}

/// Opens a window on `app` and runs it until it closes. Returns what follows.
fn open_window(app: &mut DeckApp, minimized: bool) -> Result<Next, String> {
    let place = app.shell.place;
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("DrawerDeck")
        .with_app_id("deck-host")
        .with_inner_size(place.size.unwrap_or(WINDOW_SIZE))
        .with_min_inner_size(WINDOW_MIN_SIZE)
        .with_maximized(place.maximized)
        .with_resizable(true)
        .with_icon(Arc::new(window_icon()));
    if let Some(position) = place.position {
        viewport = viewport.with_position(position);
    }
    let options = eframe::NativeOptions {
        viewport,
        centered: place.position.is_none(),
        ..Default::default()
    };
    let asked = asked_for(app.shell.calls, app.shell.reopening) && !minimized;
    // Whatever asked for this window has it now.
    app.shell.calls = Calls::default();
    app.shell.to_tray = false;
    app.shell.reopening = false;
    app.shell.opened_at = Instant::now();
    let result = eframe::run_native(
        "DrawerDeck",
        options,
        Box::new(|cc| {
            app.window_opened(&cc.egui_ctx, minimized);
            app.shell.waker.window(Some(cc.egui_ctx.clone()));
            if asked {
                app.shell.raise_window();
            }
            Ok(Box::new(AppWindow(app)))
        }),
    );
    app.shell.waker.window(None);
    app.window_closed();
    result.map_err(|error| error.to_string())?;
    let next = after_window(app.quitting, app.shell.reopening, app.shell.to_tray);
    if next == Next::Hidden {
        app.tell_it_keeps_running();
    }
    Ok(next)
}

/// Starts this program anew, with the options it has less the minimised start,
/// for the case that no window can be opened any more. True when it started.
fn start_again(app: &mut DeckApp) -> bool {
    let Ok(current) = std::env::current_exe() else {
        return false;
    };
    let path = crate::autostart::launch_path(std::env::var("APPIMAGE").ok().as_deref(), &current);
    let args: Vec<_> = std::env::args_os()
        .skip(1)
        .filter(|arg| arg != crate::autostart::MINIMIZED_ARG)
        .collect();
    app.shell.release_name();
    app.shutdown_host();
    crate::update_ui::start_detached(&path, &args)
}

/// Window and taskbar icon: the DrawerDeck mark, the same bytes as the header.
pub(crate) fn window_icon() -> egui::IconData {
    egui::IconData {
        rgba: theme::BRAND_MARK_RGBA.to_vec(),
        width: theme::BRAND_MARK_SIZE,
        height: theme::BRAND_MARK_SIZE,
    }
}

/// The window: it shows the app, and ends without ending it.
struct AppWindow<'a>(&'a mut DeckApp);

impl eframe::App for AppWindow<'_> {
    /// Also runs while the window is minimised, when nothing is drawn.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.0.tick(Some(ctx));
        self.0.handle_window(ctx);
        // egui zooms with Ctrl and Plus, Minus, Equals or 0 at the end of the frame, before a key
        // recorder could see them: the zoom is off while a recorder waits for keys.
        let recording = self.0.buttons.recording_keys();
        ctx.options_mut(|options| options.zoom_with_keyboard = !recording);
        // Timers are polled a few times per second, so that new codes, requests and
        // devices show up promptly without a busy loop.
        ctx.request_repaint_after(REPAINT_INTERVAL);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.draw(ui);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        GROUND.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.0.window_closed();
    }
}

/// Whether the window has the keyboard now. `InputState::focused` is that of the
/// last frame drawn, and a minimised or covered window may draw none; what is said
/// about the viewport is kept up to date without one.
fn has_focus(input: &egui::InputState) -> bool {
    input.viewport().focused == Some(true)
}

impl DeckApp {
    /// What the X, the icon and its menu ask of the window that is open.
    fn handle_window(&mut self, ctx: &egui::Context) {
        let open = std::mem::take(&mut self.shell.calls.open);
        let quit = std::mem::take(&mut self.shell.calls.quit);
        // The icon's "Devices ..." opens the window at Devices, without changing the section remembered for later.
        if std::mem::take(&mut self.shell.calls.devices) {
            self.show_section(Section::Devices);
        }
        let (close_requested, focused, minimized) = ctx.input(|input| {
            let viewport = input.viewport();
            (
                viewport.close_requested(),
                has_focus(input),
                viewport.minimized == Some(true),
            )
        });
        if !minimized {
            self.remember_place(ctx);
        }
        // A window that stays shows a request or a failure itself. One that is closing
        // does not, so that they bring up the next one.
        if !close_requested {
            self.shell.calls.request = false;
            self.shell.calls.failed = false;
        }
        if quit {
            self.request_quit(ctx);
        } else if open {
            let open_for = self.shell.opened_at.elapsed();
            match raise_step(self.shell.wayland, focused, open_for) {
                Raise::Nothing => {}
                Raise::Focus => {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                Raise::Reopen => {
                    self.shell.reopening = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
        if !close_requested || self.shell.reopening {
            return;
        }
        match close_step(
            self.quitting,
            self.settings.keep_running_on_close(),
            self.settings.start_with_pc(),
            self.shell.tray_state(),
        ) {
            Close::Quit => {
                self.quitting = true;
                self.shell.closing();
            }
            Close::ToTray => self.shell.to_tray = true,
            Close::Minimize => {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                if !self.settings.kept_running_told() {
                    self.kept_running_due = true;
                }
            }
        }
    }

    fn remember_place(&mut self, ctx: &egui::Context) {
        ctx.input(|input| {
            let viewport = input.viewport();
            let maximized = viewport.maximized == Some(true);
            self.shell.place.maximized = maximized;
            // A maximised window keeps the size and place it had before.
            if !maximized {
                if let Some(inner) = viewport.inner_rect {
                    self.shell.place.size = Some(inner.size());
                }
                self.shell.place.position = viewport.outer_rect.map(|outer| outer.min);
            }
        });
    }

    /// The first time only the icon stays, the system says where the app is.
    fn tell_it_keeps_running(&mut self) {
        if self.settings.kept_running_told() {
            return;
        }
        if self
            .shell
            .tray
            .as_ref()
            .is_some_and(Tray::notify_still_running)
        {
            self.settings.mark_kept_running_told();
        }
    }

    /// The devices with a connection open, in the icon's menu.
    pub(crate) fn tell_tray(&self) {
        if let Some(tray) = &self.shell.tray {
            tray.set_devices(&self.connected_devices());
        }
    }

    /// Takes what the icon has said since the last look, and ends the connections it asked to end.
    pub(crate) fn hear_tray(&mut self) {
        self.shell.take_signals();
        for device_id in self.shell.take_disconnects() {
            if let Some(host) = &self.host {
                host.disconnect_device(&device_id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shell with no tray and no window, the state after the window closed.
    fn hidden_shell(signals: Receiver<Signal>) -> Shell {
        Shell {
            waker: Waker::default(),
            tray: None,
            signals,
            disconnects: Vec::new(),
            watch: TrayWatch::none(),
            calls: Calls::default(),
            wayland: false,
            opened_at: Instant::now(),
            to_tray: false,
            reopening: false,
            place: Place::default(),
        }
    }

    #[test]
    fn a_disconnect_from_the_icon_is_kept_while_no_window_is_open() {
        let (sender, signals) = channel();
        let mut shell = hidden_shell(signals);
        sender
            .send(Signal::Disconnect("phone-1".to_string()))
            .expect("sent");
        sender
            .send(Signal::Disconnect("phone-2".to_string()))
            .expect("sent");
        shell.take_signals();
        assert_eq!(shell.take_disconnects(), ["phone-1", "phone-2"]);
        assert!(
            shell.take_disconnects().is_empty(),
            "each ask is taken once"
        );
    }

    #[test]
    fn devices_from_the_icon_open_the_window_at_devices() {
        let (sender, signals) = channel();
        let mut shell = hidden_shell(signals);
        sender.send(Signal::Devices).expect("sent");
        shell.take_signals();
        assert!(shell.calls.open);
        assert!(shell.calls.devices);
    }

    /// What the window system says about a window with or without the keyboard.
    fn said(focused: bool) -> egui::RawInput {
        let mut raw = egui::RawInput {
            focused,
            ..Default::default()
        };
        raw.viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .focused = Some(focused);
        raw
    }

    #[test]
    fn a_window_that_lost_the_focus_while_nothing_was_drawn_does_not_have_it() {
        let ctx = egui::Context::default();
        let mut drawn = ctx.run_ui(said(true), |ui| {
            assert!(ui.ctx().input(has_focus));
        });
        drawn.textures_delta.clear();
        // Minimised or covered: the window system sends no frames, only the logic runs.
        let _ = ctx.run_logic(&said(false), |ctx| {
            assert!(!ctx.input(has_focus), "the focus of the last frame drawn");
        });
        let _ = ctx.run_logic(&said(true), |ctx| assert!(ctx.input(has_focus)));
    }
}
