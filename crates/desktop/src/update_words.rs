//! The words of an update: the Settings row and the notice bar, for each state of
//! `UpdateModel`. Pure: a button names the
//! `UiAction` it starts, and the window carries it out (`update_ui.rs`).

use deck_host::update::{Install, Version};

use crate::look::colors::{BLUE, CORAL, GREEN, SLATE, Tint};
use crate::update_model::{Status, UpdateModel, progress_fraction};
use crate::update_ui::UiAction;

pub const NOT_CONFIGURED_LINE: &str = "Updates are not set up in this build.";
pub const CHECK_FAILED_LINE: &str =
    "Could not look for a new version. Check the internet connection.";
pub const NO_FILE_LINE: &str = "Get it on the download page.";
pub const KEEP_LINE: &str = "Nothing is installed without your click.";
pub const RESTART_LINE: &str =
    "DrawerDeck closes for a moment and opens again. Your buttons and devices stay.";
pub const INSTALLER_LINE: &str = "The installer opens next and asks once more.";
pub const CONFIRM_LINE: &str = "DrawerDeck will close and the installer will open. Continue?";

/// One button: its words, the action it starts, its colour, whether it is lit, and
/// whether it can be pressed now.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub words: &'static str,
    pub action: UiAction,
    pub tint: Tint,
    pub lit: bool,
    pub enabled: bool,
}

/// The Settings row for the update: its small line and its buttons.
#[derive(Debug, Clone, PartialEq)]
pub struct RowView {
    pub line: String,
    /// The line is a failure and is drawn in the danger colour.
    pub danger: bool,
    pub steps: Vec<Step>,
}

/// The notice bar for the update, when the state needs one.
#[derive(Debug, Clone, PartialEq)]
pub struct BarView {
    pub picture: &'static str,
    pub tint: Tint,
    pub title: String,
    pub line: String,
    /// How far the download has come, 0 to 1; None while the total is not known.
    pub meter: Option<f32>,
    /// Whether "Later" is offered; it hides the bar until the next start.
    pub later: bool,
    pub steps: Vec<Step>,
}

/// What stands above Quit: one short line about the version and the buttons of
/// the Settings row, so that the two always show the same state.
#[derive(Debug, Clone, PartialEq)]
pub struct MenuView {
    pub line: String,
    pub steps: Vec<Step>,
}

/// The version as a person reads it: "0.2.0 alpha" while the major number is 0
/// (`Version::label`). Text that is not a version is kept as it is.
pub fn read(version: &str) -> String {
    Version::parse(version).map_or_else(|| version.to_string(), |version| version.label())
}

/// The version's line when nothing else is to be said.
pub fn version_line(current: &str) -> String {
    format!("Version {}", read(current))
}

/// What stands above Quit for `model`. Only the line and the words of the check
/// are shorter than the Settings row's; the buttons are the row's own.
pub fn menu(model: &UpdateModel, install: &Install, has_file: bool, current: &str) -> MenuView {
    let version = version_of(model);
    let line = match &model.status {
        Status::NotConfigured | Status::Idle => version_line(current),
        Status::Checking => "Checking".to_string(),
        Status::UpToDate => format!("Version {} is the newest", read(current)),
        Status::CheckFailed => "Could not check".to_string(),
        Status::Available => format!("Version {} is here", offered_version(model)),
        Status::Downloading(_) => format!("Loading version {version}"),
        Status::Installing => format!("Installing version {version}"),
        Status::ReadyToRun if model.confirm_install => CONFIRM_LINE.to_string(),
        Status::ReadyToRestart | Status::ReadyToRun => format!("Version {version} is ready"),
        Status::Saved(_) => format!("Version {version} was saved"),
        Status::Failed(_) => format!("Could not load version {version}"),
        Status::OpenFailed(_) => "Could not open the page".to_string(),
    };
    let mut steps = row(model, install, has_file, current).steps;
    for step in &mut steps {
        if step.action == UiAction::Check {
            step.words = if model.status == Status::CheckFailed {
                "Try again"
            } else {
                "Check for updates"
            };
        }
    }
    MenuView { line, steps }
}

/// A button that starts `action`, in `tint`, lit or not.
fn step(words: &'static str, action: UiAction, tint: Tint, lit: bool) -> Step {
    Step {
        words,
        action,
        tint,
        lit,
        enabled: true,
    }
}

/// The version the update is about, as it is read: the one being moved, else the one offered.
fn version_of(model: &UpdateModel) -> String {
    read(
        &model
            .target_version
            .clone()
            .or_else(|| model.latest.as_ref().map(|info| info.version.clone()))
            .unwrap_or_default(),
    )
}

/// The offered version, as the offer's words say it.
fn offered_version(model: &UpdateModel) -> String {
    read(
        &model
            .latest
            .as_ref()
            .map(|info| info.version.clone())
            .unwrap_or_default(),
    )
}

/// Whether this install takes the offered file in the window: Install or Restart. A
/// file that can only be saved, or a package, is got from the download page instead.
fn installable(install: &Install, has_file: bool) -> bool {
    has_file && !matches!(install, Install::SaveOnly)
}

/// The Settings row for `model`. `current` is the version this build runs.
pub fn row(model: &UpdateModel, install: &Install, has_file: bool, current: &str) -> RowView {
    let check = |enabled: bool| Step {
        enabled,
        ..step("Check now", UiAction::Check, SLATE, false)
    };
    let plain = |line: String, steps: Vec<Step>| RowView {
        line,
        danger: false,
        steps,
    };
    let failed = |line: String, steps: Vec<Step>| RowView {
        line,
        danger: true,
        steps,
    };
    let version = version_of(model);
    match &model.status {
        Status::NotConfigured => plain(NOT_CONFIGURED_LINE.to_string(), Vec::new()),
        Status::Idle => plain(
            format!("Version {} is the newest", read(current)),
            vec![check(true)],
        ),
        Status::Checking => plain("Checking".to_string(), vec![check(false)]),
        Status::UpToDate => plain("Up to date".to_string(), vec![check(true)]),
        Status::CheckFailed => failed(CHECK_FAILED_LINE.to_string(), vec![check(true)]),
        Status::Available => {
            let offered = offered_version(model);
            if installable(install, has_file) {
                plain(
                    format!("Version {offered} is here. You have {}.", read(current)),
                    vec![install_step()],
                )
            } else {
                plain(
                    format!("Version {offered} is here. {NO_FILE_LINE}"),
                    vec![open_page_step()],
                )
            }
        }
        Status::Downloading(_) => plain(format!("Loading version {version}"), Vec::new()),
        Status::Installing => plain(format!("Installing version {version}"), Vec::new()),
        Status::ReadyToRestart => plain(
            format!("Version {version} is ready. Restart to use it."),
            vec![step("Restart now", UiAction::Restart, BLUE, true)],
        ),
        Status::ReadyToRun if model.confirm_install => {
            plain(CONFIRM_LINE.to_string(), confirm_steps())
        }
        Status::ReadyToRun => plain(
            format!("Version {version} is ready. The installer asks once more."),
            vec![step("Install", UiAction::AskInstall, BLUE, true)],
        ),
        Status::Saved(path) => plain(
            format!(
                "Version {version} was saved to {}. Install it from there, then restart DrawerDeck.",
                path.display()
            ),
            Vec::new(),
        ),
        Status::Failed(message) => failed(
            message.clone(),
            vec![step("Try again", UiAction::Download, BLUE, true)],
        ),
        Status::OpenFailed(message) => failed(message.clone(), vec![open_page_step()]),
    }
}

/// The notice bar for `model`, or None for a state that has no bar.
pub fn bar(model: &UpdateModel, install: &Install, has_file: bool) -> Option<BarView> {
    let version = version_of(model);
    let view = |picture: &'static str,
                tint: Tint,
                title: String,
                line: String,
                later: bool,
                steps: Vec<Step>| BarView {
        picture,
        tint,
        title,
        line,
        meter: None,
        later,
        steps,
    };
    match &model.status {
        Status::Available => {
            let (line, steps) = if installable(install, has_file) {
                (KEEP_LINE.to_string(), vec![install_step()])
            } else {
                (NO_FILE_LINE.to_string(), vec![open_page_step()])
            };
            Some(view(
                "sparkle",
                BLUE,
                format!("Version {} is here", offered_version(model)),
                line,
                true,
                steps,
            ))
        }
        Status::Downloading(progress) => {
            let (line, meter) = if progress.total == 0 {
                ("Loading…".to_string(), None)
            } else {
                (
                    format!(
                        "{} of {} MB",
                        megabytes(progress.received),
                        megabytes(progress.total)
                    ),
                    Some(progress_fraction(*progress)),
                )
            };
            Some(BarView {
                meter,
                ..view(
                    "sparkle",
                    BLUE,
                    format!("Loading version {version}"),
                    line,
                    false,
                    Vec::new(),
                )
            })
        }
        Status::Installing => Some(view(
            "sparkle",
            BLUE,
            format!("Installing version {version}"),
            RESTART_LINE.to_string(),
            false,
            Vec::new(),
        )),
        Status::ReadyToRestart => Some(view(
            "check-circle",
            GREEN,
            format!("Version {version} is ready"),
            RESTART_LINE.to_string(),
            true,
            vec![step("Restart now", UiAction::Restart, BLUE, true)],
        )),
        Status::ReadyToRun if model.confirm_install => Some(view(
            "check-circle",
            GREEN,
            format!("Version {version} is ready"),
            CONFIRM_LINE.to_string(),
            false,
            confirm_steps(),
        )),
        Status::ReadyToRun => Some(view(
            "check-circle",
            GREEN,
            format!("Version {version} is ready"),
            INSTALLER_LINE.to_string(),
            true,
            vec![step("Install", UiAction::AskInstall, BLUE, true)],
        )),
        Status::Failed(message) => Some(view(
            "warning",
            CORAL,
            "The new version could not be loaded".to_string(),
            message.clone(),
            true,
            vec![step("Try again", UiAction::Download, BLUE, true)],
        )),
        Status::NotConfigured
        | Status::Idle
        | Status::Checking
        | Status::UpToDate
        | Status::CheckFailed
        | Status::Saved(_)
        | Status::OpenFailed(_) => None,
    }
}

/// The button that takes an offer into this install: download, then install.
fn install_step() -> Step {
    step("Install", UiAction::Download, BLUE, true)
}

fn open_page_step() -> Step {
    step("Open the page", UiAction::OpenPage, BLUE, true)
}

/// Cancel and Run installer, for the Windows installer's confirm click.
fn confirm_steps() -> Vec<Step> {
    vec![
        step("Cancel", UiAction::CancelInstall, SLATE, false),
        step("Run installer", UiAction::RunInstaller, BLUE, true),
    ]
}

/// A download size in whole megabytes, as the bar says it: "6 of 11 MB".
pub fn megabytes(bytes: u64) -> String {
    (bytes.saturating_add(500_000) / 1_000_000).to_string()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use deck_host::update::{DownloadProgress, UpdateInfo, Verified};

    use super::*;
    use crate::update_model::Status;

    const CURRENT: &str = env!("CARGO_PKG_VERSION");

    fn info(version: &str) -> UpdateInfo {
        UpdateInfo {
            version: version.to_string(),
            notes: String::new(),
            html_url: format!("https://github.com/Caneroma/DrawerDeck/releases/tag/v{version}"),
            assets: Vec::new(),
        }
    }

    fn model(status: Status) -> UpdateModel {
        UpdateModel {
            status,
            latest: Some(info("0.3.0")),
            target_version: Some("0.3.0".to_string()),
            ..UpdateModel::default()
        }
    }

    fn appimage() -> Install {
        Install::ReplaceAppImage {
            path: PathBuf::from("/opt/DrawerDeck.AppImage"),
        }
    }

    fn verified() -> Verified {
        Verified {
            path: PathBuf::from("/data/updates/drawerdeck-0.3.0-linux-x86_64.tar.gz"),
            sha256: "ab".repeat(32),
        }
    }

    fn step(words: &'static str, action: UiAction, tint: Tint, lit: bool) -> Step {
        Step {
            words,
            action,
            tint,
            lit,
            enabled: true,
        }
    }

    fn check_now(enabled: bool) -> Step {
        Step {
            enabled,
            ..step("Check now", UiAction::Check, SLATE, false)
        }
    }

    fn words_of(view: &RowView) -> Vec<&'static str> {
        view.steps.iter().map(|step| step.words).collect()
    }

    /// A version is read with "alpha" below 1.0, and text that is not a version is kept.
    #[test]
    fn a_version_is_read_as_alpha_below_one_and_plain_from_one_up() {
        assert_eq!(read("0.3.0"), "0.3.0 alpha");
        assert_eq!(read("1.0.0"), "1.0.0");
        assert_eq!(read("soon"), "soon");
    }

    #[test]
    fn the_row_of_a_check_says_the_newest_then_checking_then_up_to_date() {
        let idle = row(&UpdateModel::new(), &appimage(), true, CURRENT);
        assert_eq!(
            idle.line,
            format!("Version {} is the newest", read(CURRENT))
        );
        assert_eq!(idle.steps, [check_now(true)]);
        assert!(!idle.danger);

        let checking = row(&model(Status::Checking), &appimage(), true, CURRENT);
        assert_eq!(checking.line, "Checking");
        assert_eq!(
            checking.steps,
            [check_now(false)],
            "no second check while one runs"
        );

        let up_to_date = row(&model(Status::UpToDate), &appimage(), true, CURRENT);
        assert_eq!(up_to_date.line, "Up to date");
        assert_eq!(up_to_date.steps, [check_now(true)]);
    }

    #[test]
    fn a_failed_check_is_said_plainly_in_the_danger_colour() {
        let view = row(&model(Status::CheckFailed), &appimage(), true, CURRENT);
        assert_eq!(view.line, CHECK_FAILED_LINE);
        assert_eq!(
            view.line,
            "Could not look for a new version. Check the internet connection."
        );
        assert!(view.danger);
        assert_eq!(view.steps, [check_now(true)]);
    }

    #[test]
    fn a_build_without_a_key_says_so_and_offers_no_button() {
        let view = row(&model(Status::NotConfigured), &appimage(), true, CURRENT);
        assert_eq!(view.line, "Updates are not set up in this build.");
        assert!(view.steps.is_empty());
    }

    #[test]
    fn an_offer_with_its_file_is_installed_with_one_click() {
        let view = row(&model(Status::Available), &appimage(), true, CURRENT);
        assert_eq!(
            view.line,
            format!("Version 0.3.0 alpha is here. You have {}.", read(CURRENT))
        );
        assert_eq!(
            view.steps,
            [step("Install", UiAction::Download, BLUE, true)]
        );
    }

    #[test]
    fn a_file_that_can_only_be_saved_is_got_from_the_download_page() {
        let view = row(&model(Status::Available), &Install::SaveOnly, true, CURRENT);
        assert_eq!(
            view.line,
            "Version 0.3.0 alpha is here. Get it on the download page."
        );
        assert_eq!(
            view.steps,
            [step("Open the page", UiAction::OpenPage, BLUE, true)]
        );
        let bar = bar(&model(Status::Available), &Install::SaveOnly, true).expect("bar");
        assert_eq!(bar.line, NO_FILE_LINE);
    }

    #[test]
    fn an_offer_without_a_file_goes_to_the_download_page() {
        let view = row(&model(Status::Available), &appimage(), false, CURRENT);
        assert_eq!(
            view.line,
            "Version 0.3.0 alpha is here. Get it on the download page."
        );
        assert_eq!(
            view.steps,
            [step("Open the page", UiAction::OpenPage, BLUE, true)]
        );
    }

    #[test]
    fn a_download_in_progress_says_which_version_and_offers_no_button() {
        let status = Status::Downloading(DownloadProgress {
            received: 6_000_000,
            total: 11_000_000,
        });
        let view = row(&model(status), &appimage(), true, CURRENT);
        assert_eq!(view.line, "Loading version 0.3.0 alpha");
        assert!(view.steps.is_empty());
    }

    #[test]
    fn an_install_in_progress_offers_no_button() {
        let view = row(&model(Status::Installing), &appimage(), true, CURRENT);
        assert_eq!(view.line, "Installing version 0.3.0 alpha");
        assert!(view.steps.is_empty());
    }

    #[test]
    fn a_new_version_in_place_is_restarted_with_restart_now() {
        let view = row(&model(Status::ReadyToRestart), &appimage(), true, CURRENT);
        assert_eq!(
            view.line,
            "Version 0.3.0 alpha is ready. Restart to use it."
        );
        assert_eq!(
            view.steps,
            [step("Restart now", UiAction::Restart, BLUE, true)]
        );
    }

    #[test]
    fn a_windows_installer_asks_once_more_and_then_runs_after_a_second_click() {
        let ready = model(Status::ReadyToRun);
        let view = row(&ready, &Install::RunInstaller, true, CURRENT);
        assert_eq!(
            view.line,
            "Version 0.3.0 alpha is ready. The installer asks once more."
        );
        assert_eq!(words_of(&view), ["Install"]);

        let mut asking = ready;
        asking.confirm_install = true;
        let view = row(&asking, &Install::RunInstaller, true, CURRENT);
        assert_eq!(view.line, CONFIRM_LINE);
        assert_eq!(
            view.steps,
            [
                step("Cancel", UiAction::CancelInstall, SLATE, false),
                step("Run installer", UiAction::RunInstaller, BLUE, true),
            ]
        );
    }

    #[test]
    fn a_saved_file_says_where_it_is() {
        let saved = model(Status::Saved(verified().path));
        let view = row(&saved, &Install::SaveOnly, true, CURRENT);
        assert_eq!(
            view.line,
            "Version 0.3.0 alpha was saved to /data/updates/drawerdeck-0.3.0-linux-x86_64.tar.gz. Install it from there, then restart DrawerDeck."
        );
        assert!(view.steps.is_empty());
    }

    #[test]
    fn a_failed_download_is_plain_and_can_be_tried_again() {
        let failed = model(Status::Failed("The download was cut short.".to_string()));
        let view = row(&failed, &appimage(), true, CURRENT);
        assert_eq!(view.line, "The download was cut short.");
        assert!(view.danger);
        assert_eq!(
            view.steps,
            [step("Try again", UiAction::Download, BLUE, true)]
        );
    }

    #[test]
    fn a_release_page_that_will_not_open_is_offered_again() {
        let failed = model(Status::OpenFailed("Couldn't open the browser.".to_string()));
        let view = row(&failed, &appimage(), false, CURRENT);
        assert_eq!(view.line, "Couldn't open the browser.");
        assert!(view.danger);
        assert_eq!(
            view.steps,
            [step("Open the page", UiAction::OpenPage, BLUE, true)]
        );
    }

    #[test]
    fn the_bar_is_shown_for_an_offer_a_download_an_install_and_a_failure_only() {
        let progress = DownloadProgress {
            received: 1,
            total: 2,
        };
        let shown = [
            Status::Available,
            Status::Downloading(progress),
            Status::Installing,
            Status::ReadyToRestart,
            Status::ReadyToRun,
            Status::Failed(String::new()),
        ];
        for status in shown {
            assert!(
                bar(&model(status.clone()), &appimage(), true).is_some(),
                "{status:?} has a bar"
            );
        }
        let quiet = [
            Status::Idle,
            Status::Checking,
            Status::UpToDate,
            Status::CheckFailed,
            Status::NotConfigured,
            Status::Saved(PathBuf::from("/x")),
            Status::OpenFailed(String::new()),
        ];
        for status in quiet {
            assert!(
                bar(&model(status.clone()), &appimage(), true).is_none(),
                "{status:?} has no bar"
            );
        }
    }

    #[test]
    fn the_offer_bar_says_the_version_and_offers_install_and_later() {
        let view = bar(&model(Status::Available), &appimage(), true).expect("bar");
        assert_eq!(view.picture, "sparkle");
        assert_eq!(view.tint, BLUE);
        assert_eq!(view.title, "Version 0.3.0 alpha is here");
        assert_eq!(view.line, KEEP_LINE);
        assert!(view.later);
        assert_eq!(
            view.steps,
            [step("Install", UiAction::Download, BLUE, true)]
        );
        assert_eq!(view.meter, None);
    }

    #[test]
    fn the_offer_bar_without_a_file_points_to_the_download_page() {
        let view = bar(&model(Status::Available), &appimage(), false).expect("bar");
        assert_eq!(view.line, NO_FILE_LINE);
        assert_eq!(
            view.steps,
            [step("Open the page", UiAction::OpenPage, BLUE, true)]
        );
    }

    #[test]
    fn the_loading_bar_shows_megabytes_and_a_meter_and_no_button() {
        let status = Status::Downloading(DownloadProgress {
            received: 6_000_000,
            total: 11_000_000,
        });
        let view = bar(&model(status), &appimage(), true).expect("bar");
        assert_eq!(view.title, "Loading version 0.3.0 alpha");
        assert_eq!(view.line, "6 of 11 MB");
        let meter = view.meter.expect("meter");
        assert!((meter - 6.0 / 11.0).abs() < 0.001, "{meter}");
        assert!(!view.later);
        assert!(view.steps.is_empty());
    }

    #[test]
    fn the_loading_bar_without_a_known_total_has_no_meter() {
        let status = Status::Downloading(DownloadProgress {
            received: 6_000_000,
            total: 0,
        });
        let view = bar(&model(status), &appimage(), true).expect("bar");
        assert_eq!(view.line, "Loading…");
        assert_eq!(view.meter, None);
    }

    #[test]
    fn the_ready_bar_restarts_with_restart_now() {
        let view = bar(&model(Status::ReadyToRestart), &appimage(), true).expect("bar");
        assert_eq!(view.picture, "check-circle");
        assert_eq!(view.tint, GREEN);
        assert_eq!(view.title, "Version 0.3.0 alpha is ready");
        assert_eq!(view.line, RESTART_LINE);
        assert!(view.later);
        assert_eq!(
            view.steps,
            [step("Restart now", UiAction::Restart, BLUE, true)]
        );
    }

    #[test]
    fn the_windows_bar_asks_before_the_installer_and_then_confirms() {
        let ready = model(Status::ReadyToRun);
        let view = bar(&ready, &Install::RunInstaller, true).expect("bar");
        assert_eq!(view.line, INSTALLER_LINE);
        assert!(view.later);
        assert_eq!(
            view.steps,
            [step("Install", UiAction::AskInstall, BLUE, true)]
        );

        let mut asking = ready;
        asking.confirm_install = true;
        let view = bar(&asking, &Install::RunInstaller, true).expect("bar");
        assert_eq!(view.line, CONFIRM_LINE);
        assert!(!view.later, "the confirm asks for Cancel or Run installer");
        assert_eq!(
            view.steps,
            [
                step("Cancel", UiAction::CancelInstall, SLATE, false),
                step("Run installer", UiAction::RunInstaller, BLUE, true),
            ]
        );
    }

    #[test]
    fn the_failed_bar_says_the_new_version_could_not_be_loaded() {
        let failed = model(Status::Failed(
            "Check the connection and try again.".to_string(),
        ));
        let view = bar(&failed, &appimage(), true).expect("bar");
        assert_eq!(view.picture, "warning");
        assert_eq!(view.tint, CORAL);
        assert_eq!(view.title, "The new version could not be loaded");
        assert_eq!(view.line, "Check the connection and try again.");
        assert!(view.later);
        assert_eq!(
            view.steps,
            [step("Try again", UiAction::Download, BLUE, true)]
        );
    }

    /// Every state the update can be in, with the confirm click of the Windows installer.
    fn every_state() -> Vec<UpdateModel> {
        let mut states: Vec<UpdateModel> = [
            Status::NotConfigured,
            Status::Idle,
            Status::Checking,
            Status::UpToDate,
            Status::CheckFailed,
            Status::Available,
            Status::Downloading(DownloadProgress {
                received: 1,
                total: 2,
            }),
            Status::Installing,
            Status::ReadyToRestart,
            Status::ReadyToRun,
            Status::Saved(PathBuf::from("/x")),
            Status::Failed("Why".to_string()),
            Status::OpenFailed("Why".to_string()),
        ]
        .into_iter()
        .map(model)
        .collect();
        states.push(UpdateModel {
            confirm_install: true,
            ..model(Status::ReadyToRun)
        });
        states
    }

    fn above_quit(status: Status) -> MenuView {
        menu(&model(status), &appimage(), true, CURRENT)
    }

    fn check_for_updates(enabled: bool) -> Step {
        Step {
            enabled,
            ..step("Check for updates", UiAction::Check, SLATE, false)
        }
    }

    #[test]
    fn above_quit_stands_the_version_with_a_check_until_one_was_made() {
        let view = above_quit(Status::Idle);
        assert_eq!(view.line, format!("Version {}", read(CURRENT)));
        assert_eq!(view.steps, [check_for_updates(true)]);
    }

    #[test]
    fn the_check_above_quit_reads_checking_then_the_newest_or_could_not_check() {
        let checking = above_quit(Status::Checking);
        assert_eq!(checking.line, "Checking");
        assert_eq!(checking.steps, [check_for_updates(false)]);

        let newest = above_quit(Status::UpToDate);
        assert_eq!(
            newest.line,
            format!("Version {} is the newest", read(CURRENT))
        );
        assert_eq!(newest.steps, [check_for_updates(true)]);

        let failed = above_quit(Status::CheckFailed);
        assert_eq!(failed.line, "Could not check");
        assert_eq!(
            failed.steps,
            [step("Try again", UiAction::Check, SLATE, false)]
        );
    }

    #[test]
    fn a_new_version_above_quit_has_the_blue_button_of_the_settings_row() {
        let offer = above_quit(Status::Available);
        assert_eq!(offer.line, "Version 0.3.0 alpha is here");
        assert_eq!(
            offer.steps,
            [step("Install", UiAction::Download, BLUE, true)]
        );
        let by_hand = menu(&model(Status::Available), &appimage(), false, CURRENT);
        assert_eq!(by_hand.line, "Version 0.3.0 alpha is here");
        assert_eq!(
            by_hand.steps,
            [step("Open the page", UiAction::OpenPage, BLUE, true)]
        );
    }

    #[test]
    fn in_every_state_the_buttons_above_quit_do_what_those_of_the_settings_row_do() {
        for model in every_state() {
            let row = row(&model, &appimage(), true, CURRENT);
            let menu = menu(&model, &appimage(), true, CURRENT);
            let does = |steps: &[Step]| -> Vec<(UiAction, bool, Tint, bool)> {
                steps
                    .iter()
                    .map(|s| (s.action, s.enabled, s.tint, s.lit))
                    .collect()
            };
            assert_eq!(does(&menu.steps), does(&row.steps), "{:?}", model.status);
            // Only the check has its own words here.
            for (here, there) in menu.steps.iter().zip(&row.steps) {
                if here.action != UiAction::Check {
                    assert_eq!(here.words, there.words);
                }
            }
            assert!(!menu.line.is_empty(), "{:?}", model.status);
        }
    }

    #[test]
    fn the_line_above_quit_is_short_in_every_state() {
        let lines: Vec<String> = every_state()
            .iter()
            .map(|model| menu(model, &appimage(), true, CURRENT).line)
            .collect();
        let version = format!("Version {}", read(CURRENT));
        let newest = format!("{version} is the newest");
        assert_eq!(
            lines,
            [
                version.as_str(),
                version.as_str(),
                "Checking",
                newest.as_str(),
                "Could not check",
                "Version 0.3.0 alpha is here",
                "Loading version 0.3.0 alpha",
                "Installing version 0.3.0 alpha",
                "Version 0.3.0 alpha is ready",
                "Version 0.3.0 alpha is ready",
                "Version 0.3.0 alpha was saved",
                "Could not load version 0.3.0 alpha",
                "Could not open the page",
                CONFIRM_LINE,
            ]
        );
    }

    #[test]
    fn megabytes_are_whole_millions_as_the_bar_says_them() {
        assert_eq!(megabytes(0), "0");
        assert_eq!(megabytes(6_400_000), "6");
        assert_eq!(megabytes(6_600_000), "7");
        assert_eq!(megabytes(11_000_000), "11");
    }

    #[test]
    fn no_update_word_says_open_deck_or_uses_a_technical_word() {
        let mut texts = Vec::new();
        let statuses = [
            Status::NotConfigured,
            Status::Idle,
            Status::Checking,
            Status::UpToDate,
            Status::CheckFailed,
            Status::Available,
            Status::Downloading(DownloadProgress {
                received: 1,
                total: 2,
            }),
            Status::Installing,
            Status::ReadyToRestart,
            Status::ReadyToRun,
            Status::Saved(PathBuf::from("/x")),
            Status::Failed(String::new()),
            Status::OpenFailed(String::new()),
        ];
        for status in statuses {
            let model = model(status);
            let view = row(&model, &appimage(), true, CURRENT);
            texts.push(view.line);
            if let Some(bar) = bar(&model, &appimage(), true) {
                texts.push(bar.title);
                texts.push(bar.line);
            }
        }
        for text in texts {
            assert!(!text.contains("Open Deck"), "{text}");
            for word in ["port", "bind", "API", "JSON", "!"] {
                assert!(!text.contains(word), "{word} in {text}");
            }
        }
    }
}
