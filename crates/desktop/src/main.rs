// Release builds on Windows are GUI-subsystem binaries so double-clicking
// opens the window without a console. Linux builds keep the normal subsystem.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod autostart;
mod background;
mod buttons;
mod checks;
mod device_model;
mod devices;
mod extras;
mod helpers;
mod host;
mod layout;
mod local_clock;
mod look;
mod macros;
mod notices;
mod palettes;
mod pc_name;
mod qr_plan;
mod quit;
mod run;
mod screens;
mod scroll;
mod section_head;
mod sections;
mod settings;
mod settings_section;
mod shortcuts;
mod shortcuts_sheet;
mod sidebar;
mod startup;
mod switches;
mod theme;
mod update_model;
mod update_ui;
mod update_words;
mod update_worker;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tracing_subscriber::EnvFilter;

use crate::helpers::default_data_dir;
use crate::host::LaunchConfig;

const USAGE: &str = "\
DrawerDeck: one-click desktop host for the browser client on phones and tablets

Usage: drawerdeck [OPTIONS]

Launching with no arguments starts DrawerDeck in live mode with your normal
data directory (`~/.local/share/deck` on Linux, `%LOCALAPPDATA%\\deck` on
Windows). The window shows a pairing QR code. Closing the window keeps the
host running in the background unless that is turned off in Settings: where the
desktop has a tray, the window goes and an icon stays beside the clock;
elsewhere the window is minimised. Quit DrawerDeck stops it. A second start
with the same data directory opens the window of the first.

Options:
  --data-dir <PATH>  Use another data directory (config, macros, identity, devices, cache)
  --dev              Development only: simulated usage, sensors, and input; loopback default bind
  --bind <ADDR>      Listen address override, e.g. 0.0.0.0:47653 or 127.0.0.1:47653
  --minimized        Start with only the icon beside the clock (minimised where
                     there is no tray)
  -h, --help         Show this help
";

#[derive(Debug, PartialEq, Eq)]
struct ParsedArgs {
    launch: LaunchConfig,
    help: bool,
}

fn parse_args<I>(args: I) -> Result<ParsedArgs, String>
where
    I: IntoIterator<Item = String>,
{
    let mut data_dir: Option<PathBuf> = None;
    let mut bind: Option<String> = None;
    let mut dev = false;
    let mut help = false;
    let mut minimized = false;
    let mut iter = args.into_iter();

    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--dev" => dev = true,
            "--minimized" => minimized = true,
            "-h" | "--help" => help = true,
            "--data-dir" => {
                let value = iter.next().ok_or("--data-dir needs a path")?;
                if value.trim().is_empty() {
                    return Err("--data-dir needs a non-empty path".to_string());
                }
                data_dir = Some(PathBuf::from(value));
            }
            "--bind" => {
                let value = iter
                    .next()
                    .ok_or("--bind needs an address like 0.0.0.0:47653")?;
                if value.trim().is_empty() {
                    return Err("--bind needs an address like 0.0.0.0:47653".to_string());
                }
                bind = Some(value.trim().to_string());
            }
            other if other.starts_with("--data-dir=") => {
                let value = &other["--data-dir=".len()..];
                if value.trim().is_empty() {
                    return Err("--data-dir needs a non-empty path".to_string());
                }
                data_dir = Some(PathBuf::from(value));
            }
            other if other.starts_with("--bind=") => {
                let value = other["--bind=".len()..].trim();
                if value.is_empty() {
                    return Err("--bind needs an address like 0.0.0.0:47653".to_string());
                }
                bind = Some(value.to_string());
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    Ok(ParsedArgs {
        launch: LaunchConfig {
            data_dir: data_dir.unwrap_or_else(default_data_dir),
            dev,
            bind,
            minimized,
        },
        help,
    })
}

/// Append host diagnostics to `deck-desktop.log` in the data directory. Nothing
/// is written to stdout/stderr, so a double-clicked GUI stays quiet. If the
/// file cannot be opened, logging is skipped.
fn init_logging(data_dir: &Path) {
    let _ = std::fs::create_dir_all(data_dir);
    let log_path = data_dir.join("deck-desktop.log");
    let Ok(file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
    else {
        return;
    };
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .compact()
        .with_env_filter(filter)
        .with_writer(Mutex::new(file))
        .with_target(false)
        .with_ansi(false)
        .try_init();
}

/// The words of `drawerdeck alert <words>`, when the arguments are that command: the
/// words after `alert`, joined by spaces.
fn alert_words(args: &[String]) -> Option<String> {
    let (first, rest) = args.split_first()?;
    (first == "alert").then(|| rest.join(" ").trim().to_string())
}

/// Asks the running DrawerDeck for a script's alert. Nothing else starts for it: no window,
/// no log. Prints one line; 0 when the alert was taken, 1 otherwise.
fn run_alert(words: &str) -> i32 {
    if words.is_empty() {
        println!("{}", deck_host::connections::scripts::NO_WORDS_LINE);
        return 1;
    }
    match deck_host::tray::send_script_alert(&default_data_dir(), words) {
        Ok((taken, line)) => {
            println!("{line}");
            i32::from(!taken)
        }
        Err(line) => {
            println!("{line}");
            1
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(words) = alert_words(&args) {
        std::process::exit(run_alert(&words));
    }
    let parsed = match parse_args(args) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("drawerdeck: {error}\n\n{USAGE}");
            std::process::exit(2);
        }
    };
    if parsed.help {
        println!("{USAGE}");
        return;
    }

    let launch = parsed.launch;
    init_logging(&launch.data_dir);
    crate::look::motion::read_system_setting();

    if let Err(error) = run::run(launch) {
        eprintln!("drawerdeck: couldn't open the DrawerDeck window: {error}");
        std::process::exit(1);
    }
    tracing::info!("DrawerDeck ended");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<ParsedArgs, String> {
        parse_args(args.iter().map(|arg| (*arg).to_string()))
    }

    #[test]
    fn window_icon_uses_the_brand_mark_bytes() {
        let icon = run::window_icon();
        assert_eq!(icon.width, 256);
        assert_eq!(icon.height, 256);
        assert_eq!(icon.rgba.len(), 256 * 256 * 4);
        assert_eq!(icon.rgba.as_slice(), theme::BRAND_MARK_RGBA);
    }

    #[test]
    fn no_arguments_selects_live_mode_and_standard_data_dir() {
        let parsed = parse(&[]).expect("parses");
        assert!(!parsed.help);
        assert!(!parsed.launch.dev);
        assert!(!parsed.launch.minimized);
        assert_eq!(parsed.launch.bind, None);
        assert_eq!(parsed.launch.data_dir, default_data_dir());
        assert!(parsed.launch.data_dir.ends_with("deck"));
    }

    #[test]
    fn parses_data_dir_dev_and_bind_in_both_forms() {
        let parsed = parse(&[
            "--dev",
            "--data-dir",
            "/tmp/deck test",
            "--bind",
            "127.0.0.1:47654",
        ])
        .expect("parses");
        assert!(parsed.launch.dev);
        assert_eq!(parsed.launch.data_dir, PathBuf::from("/tmp/deck test"));
        assert_eq!(parsed.launch.bind.as_deref(), Some("127.0.0.1:47654"));

        let parsed = parse(&["--data-dir=/tmp/x", "--bind=0.0.0.0:47653"]).expect("parses");
        assert!(!parsed.launch.dev);
        assert_eq!(parsed.launch.data_dir, PathBuf::from("/tmp/x"));
        assert_eq!(parsed.launch.bind.as_deref(), Some("0.0.0.0:47653"));
    }

    #[test]
    fn minimized_flag_is_a_bare_switch_and_combines_with_other_options() {
        let parsed = parse(&["--minimized"]).expect("parses");
        assert!(parsed.launch.minimized);
        assert!(!parsed.launch.dev);

        let parsed = parse(&["--dev", "--minimized", "--data-dir=/tmp/x"]).expect("parses");
        assert!(parsed.launch.minimized);
        assert!(parsed.launch.dev);
        assert_eq!(parsed.launch.data_dir, PathBuf::from("/tmp/x"));
        assert!(parse(&["--minimized=yes"]).is_err());
    }

    #[test]
    fn usage_documents_the_minimized_flag() {
        assert!(USAGE.contains("--minimized"));
        assert!(USAGE.contains("Quit"));
    }

    #[test]
    fn alert_is_a_command_of_its_own_and_its_words_are_the_rest() {
        let args =
            |list: &[&str]| -> Vec<String> { list.iter().map(|a| (*a).to_string()).collect() };
        assert_eq!(
            alert_words(&args(&["alert", "Backup", "is done"])),
            Some("Backup is done".to_string())
        );
        assert_eq!(alert_words(&args(&["alert"])), Some(String::new()));
        assert_eq!(alert_words(&args(&["--dev"])), None);
        assert_eq!(alert_words(&args(&[])), None);
    }

    #[test]
    fn help_and_errors_are_handled_without_starting_a_host() {
        assert!(parse(&["--help"]).expect("parses").help);
        assert!(parse(&["-h"]).expect("parses").help);
        assert!(parse(&["--bogus"]).is_err());
        assert!(parse(&["--data-dir"]).is_err());
        assert!(parse(&["--bind"]).is_err());
        assert!(parse(&["--bind="]).is_err());
        assert!(parse(&["--data-dir="]).is_err());
    }
}
