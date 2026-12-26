use std::io::{BufRead, BufReader, ErrorKind, IsTerminal, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use clap::{CommandFactory, FromArgMatches, Parser};
use deck_host::config::{DEFAULT_BIND, HostConfig, HostSection};
use deck_host::devices::DeviceStore;
use deck_host::discovery;
use deck_host::identity::HostIdentity;
use deck_host::input::{
    InputController, InputSink, MockInputSink, PretendDesktop, platform_desktop, platform_sink,
};
use deck_host::layout::LayoutStore;
use deck_host::macros::starter::{STARTER_TEMPLATE, create_macros_file_if_missing};
use deck_host::macros::{MacroRegistry, MacroService, MacroSettings, SystemMacroActions, probes};
use deck_host::media::{
    MediaBackend, MediaService, MediaSettings, MockMediaBackend, platform_backend,
};
use deck_host::pairing::{ApprovalRequest, ClientKind, PairingApprover, PairingManager};
use deck_host::power::{self, PowerBackend, RefusingPowerBackend};
use deck_host::qr::{PairingInfo, render_terminal_qr};
use deck_host::server::{Server, ServerDeps, ensure_crypto_provider};
use deck_host::system::{MockSystemSource, NativeSystemSource, SystemService, SystemSource};
use deck_host::update::Version;
use deck_host::usage::{UsageConfig, UsageService};
use deck_host::web::WebConfig;
use deck_protocol::Scope;
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

const DEV_BIND: &str = "127.0.0.1:47653";
const PANEL_LABEL_WIDTH: usize = 12;
const APPROVAL_LABEL_WIDTH: usize = 16;
const APPROVAL_DEVICE_MAX_CHARS: usize = 64;
const APPROVAL_ADDRESS_MAX_CHARS: usize = 96;
const LINE_WIDTH: usize = 80;

const HELP_AFTER: &str = "\
Examples:
  # Local simulated host for development (loopback only):
  drawerdeck --dev --data-dir .deck-dev --bind 127.0.0.1:47653

  # Live host on the LAN, advertising this PC's address:
  drawerdeck --advertise 192.168.1.20:47653

  # Custom config, macros, and data directory:
  drawerdeck --data-dir ./deck-data --config deck.toml --macros macros.toml

Run `drawerdeck --dev` to try pairing without provider credentials or PC input.";

#[derive(Debug, Parser)]
#[command(
    name = "drawerdeck",
    version,
    about = "Pair a phone or tablet browser with this PC over your local network.",
    after_help = HELP_AFTER
)]
struct Cli {
    /// Directory for all DrawerDeck data files and cache
    #[arg(long)]
    data_dir: Option<PathBuf>,

    /// Host settings file (TOML); defaults in data dir
    #[arg(long)]
    config: Option<PathBuf>,

    /// Macros file (TOML); defaults in data dir
    #[arg(long)]
    macros: Option<PathBuf>,

    /// Address to listen on, e.g. 0.0.0.0:47653
    #[arg(long)]
    bind: Option<String>,

    /// Simulate usage, sensors, and input for testing
    #[arg(long)]
    dev: bool,

    /// Accept every pairing request without asking (test runs only; needs --dev)
    #[arg(long, requires = "dev")]
    auto_approve: bool,

    /// Extra address:port for phones (may be repeated)
    #[arg(long = "advertise")]
    advertise: Vec<String>,
}

/// The command line. `--version` says the version as a person reads it.
fn parse_cli() -> Cli {
    // Once per run, the string lives as long as the process does.
    let label: &'static str = Box::leak(Version::current().label().into_boxed_str());
    let matches = Cli::command().version(label).get_matches();
    Cli::from_arg_matches(&matches).unwrap_or_else(|error| error.exit())
}

#[tokio::main]
async fn main() {
    let cli = parse_cli();
    init_tracing();
    ensure_crypto_provider();
    if let Err(error) = run(cli).await {
        eprintln!("drawerdeck: {error}");
        std::process::exit(1);
    }
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .compact()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_target(false)
        .without_time()
        .with_ansi(std::io::stderr().is_terminal())
        .init();
}

async fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    let data_dir = cli.data_dir.unwrap_or_else(default_data_dir);
    std::fs::create_dir_all(&data_dir)?;

    let config_path = cli.config.unwrap_or_else(|| data_dir.join("config.toml"));
    let mut config = HostConfig::load_or_create(&config_path)?;

    let dev = cli.dev || config.host.dev;
    config.host.dev = dev;
    let bind = match cli.bind {
        Some(bind) => bind,
        None if dev && config.host.bind == DEFAULT_BIND => DEV_BIND.to_string(),
        None => config.host.bind.clone(),
    };

    let macros_path = cli.macros.unwrap_or_else(|| data_dir.join("macros.toml"));
    ensure_macros_file(&macros_path, dev, &data_dir)?;
    let registry = MacroRegistry::load(&macros_path)?;

    let identity = HostIdentity::load_or_create(&data_dir, config.host.name.as_deref())?;
    let devices = DeviceStore::load(&data_dir)?;

    let system_source: Box<dyn SystemSource> = if dev {
        Box::new(MockSystemSource::new())
    } else {
        Box::new(NativeSystemSource::new(config.system.lhm_url.clone()))
    };
    let system = SystemService::start(
        system_source,
        Duration::from_millis(config.system.sample_interval_ms),
    );

    let adapters = if dev {
        UsageConfig::dev_adapters()
    } else {
        config.usage.build_adapters()
    };
    let usage = UsageService::start(
        adapters,
        Some(data_dir.join("cache").join("usage.bin")),
        config.usage.settings(),
    )
    .await;

    let input = if dev {
        let sink: Arc<dyn InputSink> = Arc::new(MockInputSink::new());
        InputController::new(sink).with_desktop(Arc::new(PretendDesktop::default()))
    } else {
        InputController::new(platform_sink()).with_desktop(platform_desktop())
    };
    let power: Arc<dyn PowerBackend> = if dev {
        Arc::new(RefusingPowerBackend)
    } else {
        power::platform_backend()
    };
    let macros = MacroService::with_icon_dir(
        registry,
        MacroSettings::default(),
        Arc::new(SystemMacroActions::new(input.clone(), Arc::clone(&power))),
        data_dir.join("macro-icons"),
    );
    macros.sweep_icons();
    let media_backend: Arc<dyn MediaBackend> = if dev {
        let pretended = Arc::new(MockMediaBackend::new());
        macros.watch_states(probes::pretended(Arc::clone(&pretended)));
        pretended
    } else {
        macros.watch_states(probes::this_pc(data_dir.join(probes::PROGRAM_MICS_FILE)));
        platform_backend(input.clone()).await
    };
    let media = MediaService::start(media_backend, MediaSettings::default());

    let pairing = PairingManager::new(
        Duration::from_secs(config.host.pairing_ttl_secs),
        SystemTime::now(),
    );
    let approver: Arc<dyn PairingApprover> = if cli.auto_approve {
        eprintln!("drawerdeck: --auto-approve accepts every pairing request (dev only)");
        Arc::new(AutoApprover)
    } else {
        Arc::new(TerminalApprover::new())
    };
    release_keys_when_ended(&input);
    let layout = Arc::new(LayoutStore::load(data_dir.join("layout.toml")));
    // A dev host gets the pretended level tools only: never this PC's sound, microphone or brightness.
    let levels = deck_host::levels::tools_for(dev, media.clone(), input.clone());
    // A dev host rings nothing and shows no message. This PC's timers ring, with no tray to tell through.
    let timers = if dev {
        deck_host::timers::TimerService::quiet(macros.clone())
    } else {
        let alarm = deck_host::timers::PcAlarm::new(
            deck_host::timers::ring::this_pc_sound(),
            Arc::new(deck_host::timers::NoTell),
        );
        deck_host::timers::TimerService::new(macros.clone(), Arc::new(alarm))
    };
    // A dev host shows pretended chats only: never this PC's programs.
    let chats = if dev {
        deck_host::chats::ChatService::pretend()
    } else {
        deck_host::chats::ChatService::system()
    };
    let alerts = deck_host::alerts::service::AlertService::start(
        macros.clone(),
        chats.clone(),
        deck_host::connections::store::ConnectionsStore::load(Some(
            data_dir.join(deck_host::connections::store::FILE_NAME),
        )),
    );
    let deps = ServerDeps {
        identity: identity.clone(),
        devices,
        pairing,
        approver,
        usage,
        system,
        macros,
        media,
        input,
        layout,
        power,
        levels,
        timers,
        chats,
        alerts,
        web: WebConfig::embedded(config.web.enabled),
    };
    let server = Server::new(deps);
    let pairing = server.pairing();

    let listener = TcpListener::bind(&bind).await?;
    let local_addr = listener.local_addr()?;
    let port = local_addr.port();
    let addresses = advertised_addresses(&config.host, &cli.advertise, local_addr, dev);
    let _advertiser = discovery::start_best_effort(
        &identity.host_id,
        &identity.host_name,
        local_addr,
        &addresses,
    );

    let initial_token = pairing.rotate_token(SystemTime::now());
    let reprint_interval =
        Duration::from_secs(config.host.pairing_ttl_secs.saturating_sub(60).max(30));

    tracing::debug!(
        bind = %local_addr,
        dev,
        data_dir = %data_dir.display(),
        config = %config_path.display(),
        macros = %macros_path.display(),
        advertised = ?addresses,
        "drawerdeck starting"
    );
    let panel_data = PairingPanelData {
        host_id: identity.host_id.clone(),
        host_name: identity.host_name.clone(),
        fingerprint: identity.fingerprint()?,
        addresses,
        data_dir: data_dir.display().to_string(),
        config_path: config_path.display().to_string(),
        macros_path: macros_path.display().to_string(),
        port,
        reprint_interval: Some(reprint_interval),
        dev,
        bind_is_loopback: local_addr.ip().is_loopback(),
    };
    print_pairing_panel(&panel_data, &initial_token.token, false)?;

    spawn_qr_reprint(Arc::clone(&pairing), panel_data, reprint_interval);

    server.serve(listener).await?;
    Ok(())
}

/// Windows keeps a key down after the program that pressed it is gone, so Ctrl+C
/// and a closed console lift what is held first. Linux lifts it by itself when
/// the virtual keyboard goes with the process.
#[cfg(windows)]
fn release_keys_when_ended(input: &InputController) {
    static INPUT: std::sync::OnceLock<InputController> = std::sync::OnceLock::new();
    // Declared here because the windows crate's console module is not enabled.
    unsafe extern "system" {
        fn SetConsoleCtrlHandler(
            handler: Option<unsafe extern "system" fn(u32) -> i32>,
            add: i32,
        ) -> i32;
    }
    unsafe extern "system" fn ended(_event: u32) -> i32 {
        if let Some(input) = INPUT.get() {
            input.release_all_keys();
        }
        // Not handled: the process ends as it would.
        0
    }
    if INPUT.set(input.clone()).is_ok() {
        // SAFETY: the handler lives as long as the program.
        unsafe { SetConsoleCtrlHandler(Some(ended), 1) };
    }
}

#[cfg(not(windows))]
fn release_keys_when_ended(_input: &InputController) {}

fn default_data_dir() -> PathBuf {
    dirs::data_local_dir()
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
        .join("deck")
}

fn advertised_addresses(
    host: &HostSection,
    cli_advertise: &[String],
    local_addr: SocketAddr,
    dev: bool,
) -> Vec<String> {
    let port = local_addr.port();
    let bind_is_loopback = local_addr.ip().is_loopback();
    let loopback_addr = bind_is_loopback.then(|| local_addr.to_string());
    let discovered = if bind_is_loopback {
        Vec::new()
    } else {
        deck_host::lan::lan_socket_addresses(port)
    };
    select_advertised_addresses(
        host,
        cli_advertise,
        port,
        dev,
        bind_is_loopback,
        loopback_addr.as_deref(),
        &discovered,
    )
}

fn select_advertised_addresses(
    host: &HostSection,
    cli_advertise: &[String],
    port: u16,
    dev: bool,
    bind_is_loopback: bool,
    loopback_addr: Option<&str>,
    discovered_lan: &[String],
) -> Vec<String> {
    let mut addresses = Vec::new();
    for address in host.advertised_addrs.iter().chain(cli_advertise.iter()) {
        push_unique(&mut addresses, address.trim());
    }
    if bind_is_loopback {
        if let Some(address) = loopback_addr {
            push_unique(&mut addresses, address);
        }
    } else {
        for address in discovered_lan {
            push_unique(&mut addresses, address);
        }
        if dev {
            push_unique(&mut addresses, &format!("127.0.0.1:{port}"));
        }
    }
    if addresses.is_empty() {
        addresses.push(format!("127.0.0.1:{port}"));
    }
    addresses
}

fn push_unique(addresses: &mut Vec<String>, candidate: &str) {
    if candidate.is_empty() || addresses.iter().any(|existing| existing == candidate) {
        return;
    }
    addresses.push(candidate.to_string());
}

#[derive(Clone)]
struct PairingPanelData {
    host_id: String,
    host_name: String,
    fingerprint: String,
    addresses: Vec<String>,
    data_dir: String,
    config_path: String,
    macros_path: String,
    port: u16,
    reprint_interval: Option<Duration>,
    dev: bool,
    bind_is_loopback: bool,
}

fn print_pairing_panel(
    data: &PairingPanelData,
    token: &str,
    refresh: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let info = PairingInfo {
        host_id: &data.host_id,
        host_name: &data.host_name,
        addresses: &data.addresses,
        fingerprint_hex: &data.fingerprint,
        token_hex: token,
    };
    let pairing_link = info
        .browser_url()
        .ok_or("No LAN address to pair with. Check the network connection.")?;
    let qr = render_terminal_qr(&pairing_link)?;
    let panel = if refresh {
        format_pairing_refresh(data, &pairing_link, &qr)
    } else {
        format_pairing_panel(data, &pairing_link, &qr)
    };
    print!("{panel}");
    let _ = std::io::stdout().flush();
    Ok(())
}

fn char_display_width(ch: char) -> usize {
    let code = ch as u32;
    if ch.is_control()
        || matches!(
            code,
            0x0300..=0x036F
                | 0x1AB0..=0x1AFF
                | 0x1DC0..=0x1DFF
                | 0x200B..=0x200F
                | 0x202A..=0x202E
                | 0x2060..=0x2064
                | 0x20D0..=0x20FF
                | 0xFE00..=0xFE0F
                | 0xFE20..=0xFE2F
                | 0xE0100..=0xE01EF
        )
    {
        return 0;
    }
    if matches!(
        code,
        0x1100..=0x115F
            | 0x2E80..=0x303E
            | 0x3041..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xA000..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE4F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x1F000..=0x1FAFF
            | 0x20000..=0x3FFFD
    ) {
        return 2;
    }
    1
}

fn display_width(text: &str) -> usize {
    text.chars().map(char_display_width).sum()
}

fn wrap_display(value: &str, max_width: usize) -> Vec<String> {
    let max_width = max_width.max(1);
    let chars: Vec<char> = value.chars().collect();
    let mut lines = Vec::new();
    let mut start = 0;
    while start < chars.len() {
        let mut end = start;
        let mut width = 0usize;
        let mut last_break: Option<usize> = None;
        while end < chars.len() {
            let ch = chars[end];
            let ch_width = char_display_width(ch);
            if width + ch_width > max_width && end > start {
                break;
            }
            width += ch_width;
            end += 1;
            if ch.is_whitespace() || matches!(ch, '/' | '\\' | ',' | ';') {
                last_break = Some(end);
            }
        }
        if end < chars.len()
            && let Some(break_at) = last_break
            && break_at > start
            && break_at < end
        {
            end = break_at;
        }
        lines.push(chars[start..end].iter().collect());
        start = end;
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn push_wrapped_prefixed(out: &mut String, prefix: &str, value: &str) {
    let prefix_width = display_width(prefix);
    let max_width = LINE_WIDTH.saturating_sub(prefix_width).max(1);
    let continuation = " ".repeat(prefix_width);
    for (index, chunk) in wrap_display(value, max_width).into_iter().enumerate() {
        if index == 0 {
            out.push_str(prefix);
        } else {
            out.push_str(&continuation);
        }
        out.push_str(&chunk);
        out.push('\n');
    }
}

fn sanitize_panel_value(value: &str) -> String {
    value
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect()
}

fn push_labeled(out: &mut String, label: &str, value: &str, label_width: usize) {
    let value = sanitize_panel_value(value);
    if !label.is_empty() && display_width(label) > label_width {
        out.push_str(&sanitize_panel_value(label));
        out.push('\n');
        push_wrapped_prefixed(out, "  ", &value);
        return;
    }
    let prefix = if label.is_empty() {
        " ".repeat(label_width + 2)
    } else {
        format!("{label:<label_width$}  ")
    };
    push_wrapped_prefixed(out, &prefix, &value);
}

fn push_addresses(out: &mut String, addresses: &[String]) {
    let sanitized: Vec<String> = addresses
        .iter()
        .map(|address| sanitize_panel_value(address.trim()))
        .collect();
    if sanitized.is_empty() {
        push_labeled(out, "Addresses", "(none)", PANEL_LABEL_WIDTH);
        return;
    }
    let joined = sanitized.join(", ");
    if PANEL_LABEL_WIDTH + 2 + display_width(&joined) <= LINE_WIDTH {
        push_labeled(out, "Addresses", &joined, PANEL_LABEL_WIDTH);
        return;
    }
    for (index, address) in sanitized.iter().enumerate() {
        let label = if index == 0 { "Addresses" } else { "" };
        push_labeled(out, label, address, PANEL_LABEL_WIDTH);
    }
}

// Panel and approval text wrap to LINE_WIDTH display columns. The raw terminal
// QR and the single-line "Pairing link: <uri>" are the only
// intentional exceptions: QR encoding and the copy-pasteable URIs must stay intact.
fn push_loopback_note(out: &mut String) {
    out.push_str("This host is listening on loopback only (this PC or an emulator).\n");
    out.push_str("For a real phone, restart with --bind 0.0.0.0:47653.\n");
    out.push_str("Use --advertise only to add another reachable address.\n");
}

fn format_pairing_panel(data: &PairingPanelData, pairing_link: &str, qr: &str) -> String {
    let mut out = String::new();
    out.push_str("D E C K   H O S T\n\n");
    out.push_str("Connect your phone to this PC.\n\n");

    push_labeled(&mut out, "Host name", &data.host_name, PANEL_LABEL_WIDTH);
    push_labeled(&mut out, "Host id", &data.host_id, PANEL_LABEL_WIDTH);
    let mode = if data.dev {
        "Development: simulated usage, sensors, and input"
    } else {
        "Live: real providers and PC sensors"
    };
    push_labeled(&mut out, "Mode", mode, PANEL_LABEL_WIDTH);
    push_addresses(&mut out, &data.addresses);
    push_labeled(&mut out, "Data dir", &data.data_dir, PANEL_LABEL_WIDTH);
    push_labeled(&mut out, "Config", &data.config_path, PANEL_LABEL_WIDTH);
    push_labeled(&mut out, "Macros", &data.macros_path, PANEL_LABEL_WIDTH);
    out.push_str("SHA-256 fingerprint\n");
    push_wrapped_prefixed(&mut out, "  ", &sanitize_panel_value(&data.fingerprint));

    if data.bind_is_loopback {
        out.push('\n');
        push_loopback_note(&mut out);
    } else if !data.dev {
        out.push('\n');
        out.push_str(&format!(
            "Use the same Wi-Fi/LAN as your phone. Allow TCP {} on private\n",
            data.port
        ));
        out.push_str("networks if your firewall asks.\n");
    }

    out.push('\n');
    out.push_str("PAIR A PHONE OR TABLET\n");
    out.push_str("  1. Make sure the phone or tablet is on the same network as this PC.\n");
    out.push_str("  2. Scan the QR code below, or open the pairing link in a browser.\n");
    out.push_str("  3. Approve the request that appears here on this PC.\n");

    out.push('\n');
    out.push_str(qr);
    if !qr.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&format!("Pairing link: {pairing_link}\n"));

    out.push('\n');
    if let Some(interval) = data.reprint_interval {
        out.push_str(&format!(
            "A fresh code prints automatically every {} seconds. Each code is single-use.\n",
            interval.as_secs()
        ));
    }
    out.push_str("Only approve a phone you just tried to pair.\n");
    out
}

fn format_pairing_refresh(data: &PairingPanelData, pairing_link: &str, qr: &str) -> String {
    let mut out = String::new();
    out.push_str("\nNEW PAIRING CODE\n\n");
    if let Some(interval) = data.reprint_interval {
        out.push_str(&format!(
            "A fresh code prints automatically every {} seconds.\n",
            interval.as_secs()
        ));
    }
    out.push_str("The previous code no longer works.\n");
    if data.bind_is_loopback {
        out.push('\n');
        push_loopback_note(&mut out);
    }
    out.push('\n');

    out.push_str(qr);
    if !qr.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&format!("Pairing link: {pairing_link}\n"));

    out.push('\n');
    out.push_str("Each code is single-use. Only approve a phone you just tried to pair.\n");
    out
}

fn spawn_qr_reprint(pairing: Arc<PairingManager>, data: PairingPanelData, interval: Duration) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        ticker.tick().await;
        loop {
            let token = pairing.next_token(&mut ticker).await;
            if let Err(error) = print_pairing_panel(&data, &token.token, true) {
                tracing::warn!(error = %error, "failed to print refreshed pairing code");
            }
        }
    });
}

fn ensure_macros_file(
    path: &Path,
    dev: bool,
    data_dir: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    if dev {
        create_macros_file_if_missing(path, &dev_macros_toml(data_dir))?;
    } else {
        create_macros_file_if_missing(path, STARTER_TEMPLATE)?;
    }
    Ok(())
}

fn dev_macros_toml(data_dir: &Path) -> String {
    let dir = data_dir.to_string_lossy();
    let dir = toml_string(&dir);
    let (echo_command, echo_args, list_command, list_args) = dev_platform_macros(&dir);

    format!(
        r##"# Sample macros generated for --dev (safe local commands for testing).
[[macros]]
id = "echo_hello"
label = "Echo Hello"
description = "Print a greeting (dev sample)"
group = "Dev"
icon = ">_"
color = "#5EEAD4"
confirm = false
command = "{echo_command}"
args = {echo_args}
timeout_secs = 10

[[macros]]
id = "list_data_directory"
label = "List Data Directory"
description = "List the Deck data directory (dev sample)"
group = "Dev"
icon = ">_"
color = "#60A5FA"
confirm = false
command = "{list_command}"
args = {list_args}
timeout_secs = 10
"##
    )
}

#[cfg(windows)]
fn dev_platform_macros(dir: &str) -> (String, String, String, String) {
    (
        "cmd".to_string(),
        r#"["/C", "echo hello"]"#.to_string(),
        "cmd".to_string(),
        format!(r#"["/C", "dir", {dir}]"#),
    )
}

#[cfg(not(windows))]
fn dev_platform_macros(dir: &str) -> (String, String, String, String) {
    (
        "sh".to_string(),
        r#"["-c", "echo hello"]"#.to_string(),
        "sh".to_string(),
        format!(r#"["-c", "ls -la \"$1\"", "deck", {dir}]"#),
    )
}

fn toml_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch.is_control() => {
                out.push_str(&format!("\\u{:04X}", ch as u32));
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

/// Accepts every pairing request. Only reachable with `--dev --auto-approve`, for the
/// browser verification script.
struct AutoApprover;

impl PairingApprover for AutoApprover {
    fn approve(&self, _request: &ApprovalRequest) -> bool {
        true
    }
}

struct TerminalApprover {
    input: Mutex<TerminalInput>,
    /// Lets the reader thread start. It reads nothing before the first request,
    /// so a host in the background runs until then.
    start: SyncSender<()>,
    /// Throws away what was typed and not yet read.
    discard_typed_ahead: Box<dyn Fn() + Send + Sync>,
}

struct TerminalInput {
    lines: Receiver<String>,
    /// A request ran out, so the next line may still be meant for it: half
    /// typed, or sent late.
    ran_out: bool,
}

impl TerminalApprover {
    fn new() -> Self {
        Self::reading(
            BufReader::new(std::io::stdin()),
            discard_typed_ahead_on_stdin,
        )
    }

    fn reading(
        keyboard: impl BufRead + Send + 'static,
        discard_typed_ahead: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let (start, started) = sync_channel(1);
        let (answers, lines) = sync_channel(TYPED_AHEAD);
        // A plain thread, so that waiting for an answer can time out and the
        // read never delays shutdown.
        std::thread::spawn(move || read_answers(keyboard, &started, &answers));
        Self {
            input: Mutex::new(TerminalInput {
                lines,
                ran_out: false,
            }),
            start,
            discard_typed_ahead: Box::new(discard_typed_ahead),
        }
    }

    #[cfg(test)]
    fn from_lines(lines: Receiver<String>) -> Self {
        Self {
            input: Mutex::new(TerminalInput {
                lines,
                ran_out: false,
            }),
            start: sync_channel(1).0,
            discard_typed_ahead: Box::new(|| {}),
        }
    }
}

/// Drops what was typed at the terminal and not yet read, half-typed lines too.
#[cfg(unix)]
fn discard_typed_ahead(terminal: std::os::fd::RawFd) {
    // SAFETY: tcflush only takes a descriptor number. On a pipe or a file it
    // fails and does nothing.
    unsafe { libc::tcflush(terminal, libc::TCIFLUSH) };
}

#[cfg(unix)]
fn discard_typed_ahead_on_stdin() {
    discard_typed_ahead(libc::STDIN_FILENO);
}

#[cfg(windows)]
fn discard_typed_ahead_on_stdin() {
    // The two kernel32 calls are declared here because the windows crate's
    // console module is not enabled in Cargo.toml, and that file stays frozen.
    const STD_INPUT_HANDLE: u32 = -10_i32 as u32;
    unsafe extern "system" {
        fn GetStdHandle(handle: u32) -> *mut std::ffi::c_void;
        fn FlushConsoleInputBuffer(console_input: *mut std::ffi::c_void) -> i32;
    }
    // SAFETY: both calls only take a handle value. On a pipe or a file the
    // flush fails and does nothing.
    unsafe {
        let input = GetStdHandle(STD_INPUT_HANDLE);
        // NULL and INVALID_HANDLE_VALUE (-1) mean there is no console input.
        if !input.is_null() && input as isize != -1 {
            let _ = FlushConsoleInputBuffer(input);
        }
    }
}

/// How often a waiting terminal approver looks whether the device has left.
const DEVICE_CHECK_INTERVAL: Duration = Duration::from_millis(100);

/// The most lines held for the next prompt to throw away.
const TYPED_AHEAD: usize = 64;

/// Sends on each line typed, from the first request on.
fn read_answers(mut keyboard: impl BufRead, started: &Receiver<()>, answers: &SyncSender<String>) {
    if started.recv().is_err() {
        return;
    }
    loop {
        let mut line = String::new();
        let closed = match keyboard.read_line(&mut line) {
            // Ctrl+D at a terminal is one empty answer; a closed pipe stays closed.
            Ok(0) => !std::io::stdin().is_terminal(),
            // Unreadable text is one empty answer too.
            Err(error) => error.kind() != ErrorKind::InvalidData,
            Ok(_) => false,
        };
        if closed || answers.send(line).is_err() {
            break;
        }
    }
}

impl PairingApprover for TerminalApprover {
    fn approve(&self, request: &ApprovalRequest) -> bool {
        let mut input = self
            .input
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let TerminalInput { lines, ran_out } = &mut *input;
        // Whatever was typed before this prompt answers nothing. The flush comes
        // before the reader's first read, so nothing slips past it then.
        (self.discard_typed_ahead)();
        let _ = self.start.try_send(());
        lines.try_iter().take(TYPED_AHEAD).for_each(drop);
        print!("{}", format_approval_request(request));
        let _ = std::io::stdout().flush();
        loop {
            if request.departed.has_left() {
                *ran_out = true;
                println!("\nThe device left before it was answered. The request was dropped.");
                return false;
            }
            let left = request.deadline.saturating_duration_since(Instant::now());
            // Looks at the device again at least every tenth of a second.
            match lines.recv_timeout(left.min(DEVICE_CHECK_INTERVAL)) {
                Ok(_) if *ran_out => {
                    *ran_out = false;
                    print!(
                        "An earlier request ended, so that line was ignored.\nType your answer again. [y/N] "
                    );
                    let _ = std::io::stdout().flush();
                }
                Ok(line) => {
                    return !request.departed.has_left() && parse_approval_answer(&line);
                }
                Err(RecvTimeoutError::Timeout) if left > DEVICE_CHECK_INTERVAL => {}
                Err(RecvTimeoutError::Timeout) => {
                    *ran_out = true;
                    println!("\nNo answer in time. The request was refused.");
                    return false;
                }
                Err(RecvTimeoutError::Disconnected) => return false,
            }
        }
    }
}

fn sanitize_prompt_field(value: &str, max_chars: usize) -> String {
    let cleaned = sanitize_panel_value(value)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if cleaned.chars().count() <= max_chars {
        return cleaned;
    }
    let keep = max_chars.saturating_sub(3);
    let mut bounded: String = cleaned.chars().take(keep).collect();
    bounded.push_str("...");
    bounded
}

fn format_approval_request(request: &ApprovalRequest) -> String {
    let browser = request.kind == ClientKind::Browser;
    let title = if browser {
        "\nA BROWSER ASKS TO PAIR\n\n"
    } else {
        "\nPAIRING REQUEST\n\n"
    };
    let mut out = String::from(title);
    let mut device = sanitize_prompt_field(&request.device_name, APPROVAL_DEVICE_MAX_CHARS);
    if device.is_empty() {
        device = "(unnamed device)".to_string();
    }
    push_labeled(&mut out, "Device", &device, APPROVAL_LABEL_WIDTH);
    let raw_address = request.remote_addr.as_deref().unwrap_or("unknown address");
    let mut address = sanitize_prompt_field(raw_address, APPROVAL_ADDRESS_MAX_CHARS);
    if address.is_empty() {
        address = "unknown address".to_string();
    }
    push_labeled(&mut out, "Address", &address, APPROVAL_LABEL_WIDTH);
    if request.scopes.is_empty() {
        push_labeled(&mut out, "Requested access", "None", APPROVAL_LABEL_WIDTH);
    } else {
        for (index, scope) in request.scopes.iter().enumerate() {
            let label = if index == 0 { "Requested access" } else { "" };
            push_labeled(&mut out, label, scope_label(*scope), APPROVAL_LABEL_WIDTH);
        }
    }
    out.push('\n');
    if browser {
        push_wrapped_prefixed(
            &mut out,
            "",
            "Browsers cannot check this PC's identity. Approve only if you opened this link yourself.",
        );
        out.push_str("Approve this browser? [y/N] ");
    } else {
        out.push_str("Only approve if you just scanned or pasted a pairing code from this PC.\n");
        out.push_str("Approve this phone? [y/N] ");
    }
    out
}

fn parse_approval_answer(line: &str) -> bool {
    let answer = line.trim().to_ascii_lowercase();
    answer == "y" || answer == "yes"
}

fn scope_label(scope: Scope) -> &'static str {
    match scope {
        Scope::UsageRead => "Usage limits",
        Scope::SystemRead => "PC metrics",
        Scope::MacrosRead => "Macros (view)",
        Scope::MacrosRun => "Macros (run)",
        Scope::InputControl => "Mouse & keyboard",
        Scope::SystemPower => "Power controls",
        Scope::ChatsRead => "AI chats",
        Scope::Unspecified => "Unspecified access",
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn help_names_drawerdeck_and_not_the_crate_name() {
        use clap::CommandFactory;
        let help = Cli::command().render_long_help().to_string();
        assert!(help.contains("drawerdeck --dev"), "{help}");
        assert!(!help.contains("deck-host"), "{help}");
        assert!(!help.contains("Open Deck"), "{help}");
    }

    use super::*;
    use deck_host::pairing::{APPROVAL_TIMEOUT, DepartureFlag};
    use std::sync::mpsc::channel;

    #[test]
    fn auto_approve_is_refused_without_dev() {
        assert!(Cli::try_parse_from(["deck-host", "--auto-approve"]).is_err());
        let cli = Cli::try_parse_from(["deck-host", "--dev", "--auto-approve"])
            .expect("auto-approve parses with --dev");
        assert!(cli.auto_approve);
        assert!(
            !Cli::try_parse_from(["deck-host", "--dev"])
                .expect("dev parses")
                .auto_approve
        );
    }

    #[test]
    fn auto_approver_accepts_any_request() {
        let request = ApprovalRequest {
            device_name: "Test Browser".to_string(),
            scopes: vec![],
            remote_addr: None,
            kind: ClientKind::Browser,
            replaces: None,
            deadline: Instant::now() + APPROVAL_TIMEOUT,
            departed: DepartureFlag::default(),
        };
        assert!(AutoApprover.approve(&request));
    }

    /// Asks in another thread, as the server does, and hands back the answer.
    fn ask(approver: &Arc<TerminalApprover>, limit: Duration) -> Receiver<bool> {
        let approver = Arc::clone(approver);
        let request = ApprovalRequest {
            device_name: "Phone".to_string(),
            scopes: vec![Scope::UsageRead],
            remote_addr: None,
            kind: ClientKind::Browser,
            replaces: None,
            deadline: Instant::now() + limit,
            departed: DepartureFlag::default(),
        };
        let (tx, rx) = channel();
        std::thread::spawn(move || tx.send(approver.approve(&request)));
        rx
    }

    /// Like `ask`, and also hands back the flag that says the device has left.
    fn ask_leaving(
        approver: &Arc<TerminalApprover>,
        limit: Duration,
    ) -> (Receiver<bool>, DepartureFlag) {
        let approver = Arc::clone(approver);
        let departed = DepartureFlag::default();
        let request = ApprovalRequest {
            device_name: "Phone".to_string(),
            scopes: vec![Scope::UsageRead],
            remote_addr: None,
            kind: ClientKind::Browser,
            replaces: None,
            deadline: Instant::now() + limit,
            departed: departed.clone(),
        };
        let (tx, rx) = channel();
        std::thread::spawn(move || tx.send(approver.approve(&request)));
        (rx, departed)
    }

    const SHORT: Duration = Duration::from_millis(200);
    const LONG: Duration = Duration::from_secs(20);
    const PATIENCE: Duration = Duration::from_secs(5);

    #[test]
    fn terminal_approval_gives_up_when_the_device_leaves() {
        let (keyboard, lines) = channel();
        let approver = Arc::new(TerminalApprover::from_lines(lines));
        let (answer, departed) = ask_leaving(&approver, LONG);
        std::thread::sleep(SHORT);
        departed.set_left();
        assert_eq!(answer.recv_timeout(Duration::from_secs(1)), Ok(false));
        // A line typed for the card that has left does not approve the next request.
        keyboard.send("y\n".to_string()).expect("type");
        assert_eq!(ask(&approver, SHORT).recv_timeout(PATIENCE), Ok(false));
    }

    #[test]
    fn terminal_approval_gives_up_at_the_deadline() {
        let (_keyboard, lines) = channel();
        let approver = Arc::new(TerminalApprover::from_lines(lines));
        assert_eq!(ask(&approver, SHORT).recv_timeout(PATIENCE), Ok(false));
    }

    #[test]
    fn terminal_yes_approves() {
        let (keyboard, lines) = channel();
        let approver = Arc::new(TerminalApprover::from_lines(lines));
        let answer = ask(&approver, LONG);
        std::thread::sleep(SHORT);
        keyboard.send("y\n".to_string()).expect("type");
        assert_eq!(answer.recv_timeout(PATIENCE), Ok(true));
    }

    #[test]
    fn lines_typed_after_time_ran_out_do_not_approve_the_next_request() {
        let (keyboard, lines) = channel();
        let approver = Arc::new(TerminalApprover::from_lines(lines));
        assert_eq!(ask(&approver, SHORT).recv_timeout(PATIENCE), Ok(false));
        keyboard.send("y\n".to_string()).expect("type");
        keyboard.send("y\n".to_string()).expect("type");
        assert_eq!(ask(&approver, SHORT).recv_timeout(PATIENCE), Ok(false));
    }

    /// A half-typed "y" finished with Enter, or a line still on its way, arrives
    /// after the next prompt is already shown.
    #[test]
    fn first_line_after_time_ran_out_is_ignored_and_asked_again() {
        let (keyboard, lines) = channel();
        let approver = Arc::new(TerminalApprover::from_lines(lines));
        assert_eq!(ask(&approver, SHORT).recv_timeout(PATIENCE), Ok(false));
        let answer = ask(&approver, LONG);
        std::thread::sleep(SHORT);
        keyboard.send("y\n".to_string()).expect("type");
        assert!(
            answer.recv_timeout(SHORT).is_err(),
            "one line must not answer"
        );
        keyboard.send("y\n".to_string()).expect("type");
        assert_eq!(answer.recv_timeout(PATIENCE), Ok(true));
    }

    /// A pseudo-terminal: what is written to the first file is typed at the
    /// second, which is the approver's keyboard.
    #[cfg(unix)]
    fn pseudo_terminal() -> (std::fs::File, std::fs::File) {
        use std::os::fd::FromRawFd;
        let (mut typist, mut keyboard) = (-1, -1);
        // SAFETY: openpty stores two new descriptors; the other arguments may be null.
        let made = unsafe {
            libc::openpty(
                &mut typist,
                &mut keyboard,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(made, 0, "openpty");
        // SAFETY: both descriptors are new and owned by nothing else.
        unsafe {
            (
                std::fs::File::from_raw_fd(typist),
                std::fs::File::from_raw_fd(keyboard),
            )
        }
    }

    #[cfg(unix)]
    fn terminal_approver() -> (std::fs::File, Arc<TerminalApprover>) {
        use std::os::fd::AsRawFd;
        let (typist, keyboard) = pseudo_terminal();
        let reader = BufReader::new(keyboard.try_clone().expect("clone"));
        let approver =
            TerminalApprover::reading(reader, move || discard_typed_ahead(keyboard.as_raw_fd()));
        (typist, Arc::new(approver))
    }

    /// Types `keys`, then gives the terminal time to take them in.
    #[cfg(unix)]
    fn type_keys(typist: &mut std::fs::File, keys: &str) {
        typist.write_all(keys.as_bytes()).expect("type");
        std::thread::sleep(SHORT);
    }

    #[cfg(unix)]
    #[test]
    fn a_yes_typed_before_the_first_request_does_not_approve_it() {
        let (mut typist, approver) = terminal_approver();
        type_keys(&mut typist, "y\n");
        assert_eq!(ask(&approver, SHORT).recv_timeout(PATIENCE), Ok(false));
    }

    #[cfg(unix)]
    #[test]
    fn a_half_typed_yes_from_before_the_first_request_is_dropped() {
        let (mut typist, approver) = terminal_approver();
        type_keys(&mut typist, "y");
        let answer = ask(&approver, LONG);
        std::thread::sleep(SHORT);
        type_keys(&mut typist, "\n");
        assert_eq!(answer.recv_timeout(PATIENCE), Ok(false));
    }

    #[cfg(unix)]
    #[test]
    fn a_yes_typed_at_the_first_prompt_approves() {
        let (mut typist, approver) = terminal_approver();
        let answer = ask(&approver, LONG);
        std::thread::sleep(SHORT);
        type_keys(&mut typist, "y\n");
        assert_eq!(answer.recv_timeout(PATIENCE), Ok(true));
    }

    fn sample_panel(dev: bool, addresses: &[&str]) -> PairingPanelData {
        PairingPanelData {
            host_id: "00000000-0000-4000-8000-000000000001".to_string(),
            host_name: "Studio PC".to_string(),
            fingerprint: "ab".repeat(32),
            addresses: addresses.iter().map(|a| (*a).to_string()).collect(),
            data_dir: "/var/lib/deck".to_string(),
            config_path: "/var/lib/deck/config.toml".to_string(),
            macros_path: "/var/lib/deck/macros.toml".to_string(),
            port: 47653,
            reprint_interval: Some(Duration::from_secs(240)),
            dev,
            bind_is_loopback: false,
        }
    }

    fn sample_pairing_link(token: &str) -> String {
        format!(
            "https://127.0.0.1:47653/#pair={token}&fp={}&host=00000000-0000-4000-8000-000000000001&name=Studio%20PC&addr=127.0.0.1%3A47653",
            "cd".repeat(32)
        )
    }

    fn assert_lines_within_width(text: &str) {
        for line in text.lines() {
            assert!(
                display_width(line) <= LINE_WIDTH,
                "line exceeds {LINE_WIDTH} columns ({}): {line}",
                display_width(line)
            );
        }
    }

    fn assert_metadata_lines_within_width(text: &str) {
        for line in text.lines() {
            let exception = line.starts_with("Pairing link: ")
                || line.chars().any(|ch| matches!(ch, '█' | '▀' | '▄'));
            if !exception {
                assert!(
                    display_width(line) <= LINE_WIDTH,
                    "line exceeds {LINE_WIDTH} columns ({}): {line}",
                    display_width(line)
                );
            }
        }
    }

    #[test]
    fn dev_panel_has_hierarchy_metadata_qr_and_link() {
        let mut data = sample_panel(true, &["127.0.0.1:47653"]);
        data.bind_is_loopback = true;
        let token = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let pairing_link = sample_pairing_link(token);
        let qr = render_terminal_qr(&pairing_link).expect("qr renders");
        let panel = format_pairing_panel(&data, &pairing_link, &qr);

        assert!(panel.contains("D E C K   H O S T"));
        assert!(panel.contains("Connect your phone to this PC."));
        assert!(panel.contains("Host name"));
        assert!(panel.contains("Studio PC"));
        assert!(panel.contains(&data.host_id));
        assert!(panel.contains("Development: simulated usage, sensors, and input"));
        assert!(!panel.contains("Live: real providers and PC sensors"));
        assert!(panel.contains("127.0.0.1:47653"));
        assert!(panel.contains("Data dir"));
        assert!(panel.contains("/var/lib/deck"));
        assert!(panel.contains("Config"));
        assert!(panel.contains("Macros"));
        assert!(panel.contains("SHA-256 fingerprint"));
        assert!(panel.contains(&data.fingerprint));
        assert!(panel.contains("This host is listening on loopback only"));
        assert!(panel.contains("For a real phone, restart with --bind 0.0.0.0:47653."));
        assert!(panel.contains("--advertise"));
        assert!(panel.contains("PAIR A PHONE OR TABLET"));
        assert!(panel.contains("same network as this PC"));
        assert!(panel.contains("open the pairing link in a browser"));
        assert!(panel.contains("Approve the request"));
        assert!(panel.contains("A fresh code prints automatically every 240 seconds."));
        assert!(panel.contains("single-use"));
        assert!(panel.contains("Only approve a phone you just tried to pair."));
        assert!(panel.contains(&qr));
        assert!(panel.contains(&format!("Pairing link: {pairing_link}\n")));
        assert_metadata_lines_within_width(&panel);

        for line in panel.lines() {
            if line.contains(token) {
                assert!(
                    line.starts_with("Pairing link: https://"),
                    "token leaked into unrelated panel line: {line}"
                );
            }
        }
    }

    #[test]
    fn display_width_handles_wide_combining_and_zero_width_characters() {
        assert_eq!(display_width("abc"), 3);
        assert_eq!(display_width("日本"), 4);
        assert_eq!(display_width("🚀"), 2);
        assert_eq!(display_width("e\u{0301}"), 1);
        assert_eq!(display_width("a\u{200d}b"), 2);

        let text = format!("设计🚀{}", "很长".repeat(30));
        let wrapped = wrap_display(&text, 20);
        assert_eq!(wrapped.concat(), text);
        assert!(wrapped.iter().all(|line| display_width(line) <= 20));
    }

    #[test]
    fn panel_text_fits_eighty_columns_and_wraps_long_values() {
        let long_path = format!(
            "/home/user/{}/config.toml",
            "very-long-directory-segment/".repeat(5)
        );
        let mut data = sample_panel(
            true,
            &[
                "192.168.100.200:47653",
                "192.168.100.201:47653",
                "a-very-long-explicit-address-label-that-exceeds-eighty-columns-by-itself.example:47653",
                "127.0.0.1:47653",
            ],
        );
        data.host_name = format!("Studio 客厅 🚀 {}", "设计的很长主机名".repeat(6));
        data.data_dir = format!("{long_path}/data");
        data.config_path = format!("{long_path}/config.toml");
        data.macros_path = format!("{long_path}/macros.toml");
        data.bind_is_loopback = true;
        let pairing_link = "https://example/#pair=1";
        let panel = format_pairing_panel(&data, pairing_link, "QR");
        assert!(display_width(&data.host_name) > LINE_WIDTH);
        assert!(display_width(&data.data_dir) > LINE_WIDTH);
        assert!(!panel.contains(&data.host_name));
        assert!(!panel.contains(&data.data_dir));
        assert_lines_within_width(&panel);
        assert!(panel.contains("Studio"));
        assert!(panel.contains("客厅"));
        assert!(panel.contains("🚀"));
        assert!(panel.contains("192.168.100.200:47653"));
        assert!(panel.contains(&data.fingerprint));
        assert!(panel.contains("This host is listening on loopback only"));

        let wrapped_name = wrap_display(&data.host_name, LINE_WIDTH - PANEL_LABEL_WIDTH - 2);
        assert_eq!(wrapped_name.concat(), data.host_name);
        assert!(
            wrapped_name
                .iter()
                .all(|line| display_width(line) <= LINE_WIDTH - PANEL_LABEL_WIDTH - 2)
        );

        let refresh = format_pairing_refresh(&data, pairing_link, "QR");
        assert_lines_within_width(&refresh);

        let approval = format_approval_request(&ApprovalRequest {
            device_name: format!("Pixel 9 Pro XL 客厅 🚀 {}", "device-name-".repeat(10)),
            scopes: vec![
                Scope::UsageRead,
                Scope::SystemRead,
                Scope::MacrosRead,
                Scope::MacrosRun,
                Scope::InputControl,
            ],
            remote_addr: Some("192.168.100.200:51234".to_string()),
            kind: ClientKind::Native,
            replaces: None,
            deadline: Instant::now() + APPROVAL_TIMEOUT,
            departed: DepartureFlag::default(),
        });
        assert_lines_within_width(&approval);
        assert!(approval.contains("客厅"));
        assert!(approval.contains("🚀"));
    }

    #[test]
    fn live_panel_distinguishes_live_mode_and_lan_note() {
        let data = sample_panel(false, &["192.168.1.20:47653"]);
        let pairing_link = sample_pairing_link("token");
        let panel = format_pairing_panel(&data, &pairing_link, "QR");

        assert!(panel.contains("Live: real providers and PC sensors"));
        assert!(!panel.contains("Development: simulated usage"));
        assert!(panel.contains("Use the same Wi-Fi/LAN as your phone."));
        assert!(panel.contains("Allow TCP 47653 on private"));
        assert!(!panel.contains("--bind 0.0.0.0:47653"));
        assert!(panel.contains("Pairing link: https://"));
        assert!(panel.contains("QR"));
    }

    #[test]
    fn dev_panel_with_lan_address_skips_loopback_note() {
        let data = sample_panel(true, &["192.168.1.20:47653", "127.0.0.1:47653"]);
        let panel = format_pairing_panel(&data, "https://example/#pair=1", "QR");
        assert!(!panel.contains("This host is listening on loopback only"));
        assert!(!panel.contains("Allow TCP 47653"));
    }

    #[test]
    fn loopback_bind_skips_discovered_addresses_and_shows_lan_note() {
        let discovered = vec![
            "192.168.0.123:47653".to_string(),
            "172.18.0.1:47653".to_string(),
        ];
        let addresses = select_advertised_addresses(
            &HostSection::default(),
            &[],
            47653,
            true,
            true,
            Some("127.0.0.1:47653"),
            &discovered,
        );
        assert_eq!(addresses, vec!["127.0.0.1:47653".to_string()]);

        let mut data = sample_panel(true, &[]);
        data.addresses = addresses;
        data.bind_is_loopback = true;
        let panel = format_pairing_panel(&data, "https://example/#pair=1", "QR");
        assert!(
            panel.contains("This host is listening on loopback only (this PC or an emulator).")
        );
        assert!(panel.contains("For a real phone, restart with --bind 0.0.0.0:47653."));
        assert!(panel.contains("Use --advertise only to add another reachable address."));
        assert!(panel.contains("127.0.0.1:47653"));
        assert!(!panel.contains("192.168.0.123"));
        assert!(!panel.contains("172.18.0.1"));
        let refresh = format_pairing_refresh(&data, "https://example/#pair=1", "QR");
        assert!(refresh.contains("This host is listening on loopback only"));
        assert_lines_within_width(&refresh);
    }

    #[test]
    fn loopback_bind_keeps_explicit_addresses_without_discovery() {
        let host = HostSection {
            advertised_addrs: vec!["192.168.1.4:1234".to_string()],
            ..HostSection::default()
        };
        let addresses = select_advertised_addresses(
            &host,
            &["10.0.0.5:47653".to_string()],
            47653,
            true,
            true,
            Some("127.0.0.1:47653"),
            &["192.168.0.123:47653".to_string()],
        );
        assert_eq!(
            addresses,
            vec![
                "192.168.1.4:1234".to_string(),
                "10.0.0.5:47653".to_string(),
                "127.0.0.1:47653".to_string(),
            ]
        );
        assert!(
            !addresses
                .iter()
                .any(|address| address == "192.168.0.123:47653")
        );

        let mut data = sample_panel(true, &[]);
        data.addresses = addresses;
        data.bind_is_loopback = true;
        let panel = format_pairing_panel(&data, "https://example/#pair=1", "QR");
        assert!(panel.contains("This host is listening on loopback only"));
        assert!(panel.contains("For a real phone, restart with --bind 0.0.0.0:47653."));
        assert!(panel.contains("10.0.0.5:47653"));
        assert!(panel.contains("127.0.0.1:47653"));

        let non_dev = select_advertised_addresses(
            &HostSection::default(),
            &[],
            47653,
            false,
            true,
            Some("[::1]:47653"),
            &["192.168.0.123:47653".to_string()],
        );
        assert_eq!(non_dev, vec!["[::1]:47653".to_string()]);
    }

    #[test]
    fn non_loopback_bind_keeps_discovered_and_dev_loopback_behavior() {
        let host = HostSection::default();
        let discovered = vec![
            "192.168.0.123:47653".to_string(),
            "172.18.0.1:47653".to_string(),
        ];
        let dev_addresses =
            select_advertised_addresses(&host, &[], 47653, true, false, None, &discovered);
        assert_eq!(
            dev_addresses,
            vec![
                "192.168.0.123:47653".to_string(),
                "172.18.0.1:47653".to_string(),
                "127.0.0.1:47653".to_string(),
            ]
        );

        let mut dev_data = sample_panel(true, &[]);
        dev_data.addresses = dev_addresses;
        dev_data.bind_is_loopback = false;
        let dev_panel = format_pairing_panel(&dev_data, "https://example/#pair=1", "QR");
        assert!(!dev_panel.contains("This host is listening on loopback only"));

        let live_addresses = select_advertised_addresses(
            &HostSection::default(),
            &["10.0.0.5:47653".to_string()],
            47653,
            false,
            false,
            None,
            &["192.168.0.123:47653".to_string()],
        );
        assert_eq!(
            live_addresses,
            vec![
                "10.0.0.5:47653".to_string(),
                "192.168.0.123:47653".to_string(),
            ]
        );
    }

    #[test]
    fn non_loopback_dev_bind_with_only_loopback_fallback_skips_loopback_note() {
        let data = sample_panel(true, &["127.0.0.1:47653"]);
        assert!(!data.bind_is_loopback);
        let panel = format_pairing_panel(&data, "https://example/#pair=1", "QR");
        assert!(!panel.contains("This host is listening on loopback only"));
    }

    #[test]
    fn refresh_panel_is_distinct_and_concise() {
        let data = sample_panel(true, &["127.0.0.1:47653"]);
        let pairing_link = sample_pairing_link("fresh-token");
        let qr = "QR-REFRESH-STUB\n";
        let refresh = format_pairing_refresh(&data, &pairing_link, qr);

        assert!(refresh.starts_with("\nNEW PAIRING CODE\n"));
        assert!(refresh.contains("A fresh code prints automatically every 240 seconds."));
        assert!(refresh.contains("The previous code no longer works."));
        assert!(refresh.contains(qr));
        assert!(refresh.contains(&format!("Pairing link: {pairing_link}\n")));
        assert!(refresh.contains("single-use"));
        assert!(refresh.contains("Only approve a phone you just tried to pair."));
        assert!(!refresh.contains("Host name"));
        assert!(!refresh.contains("Data dir"));
        assert!(!refresh.contains(&data.fingerprint));
        assert!(!refresh.contains("INFO"));
        assert!(!refresh.contains("WARN"));
    }

    #[test]
    fn approval_request_is_calm_explicit_and_lists_all_scopes() {
        let request = ApprovalRequest {
            device_name: "Pixel 9".to_string(),
            scopes: vec![
                Scope::UsageRead,
                Scope::SystemRead,
                Scope::MacrosRead,
                Scope::MacrosRun,
                Scope::InputControl,
            ],
            remote_addr: Some("192.168.1.50:51234".to_string()),
            kind: ClientKind::Native,
            replaces: None,
            deadline: Instant::now() + APPROVAL_TIMEOUT,
            departed: DepartureFlag::default(),
        };
        let prompt = format_approval_request(&request);

        assert!(prompt.starts_with("\nPAIRING REQUEST\n\n"));
        assert!(prompt.contains("Device"));
        assert!(prompt.contains("Pixel 9"));
        assert!(prompt.contains("Address"));
        assert!(prompt.contains("192.168.1.50:51234"));
        assert!(prompt.contains("Requested access"));
        assert!(prompt.contains("Usage limits"));
        assert!(prompt.contains("PC metrics"));
        assert!(prompt.contains("Macros (view)"));
        assert!(prompt.contains("Macros (run)"));
        assert!(prompt.contains("Mouse & keyboard"));
        assert!(
            prompt.contains(
                "Only approve if you just scanned or pasted a pairing code from this PC."
            )
        );
        assert!(prompt.ends_with("Approve this phone? [y/N] "));
        assert!(!prompt.contains("token"));
    }

    #[test]
    fn approval_request_sanitizes_untrusted_device_and_address() {
        let prompt = format_approval_request(&ApprovalRequest {
            device_name: format!(
                "Pixel\nApprove this phone? [y/N]\r\t\u{1b}[31m {}",
                "A".repeat(200)
            ),
            scopes: vec![Scope::UsageRead, Scope::InputControl],
            remote_addr: Some("10.0.0.5:1234\nDevice            Fake\r\t".to_string()),
            kind: ClientKind::Native,
            replaces: None,
            deadline: Instant::now() + APPROVAL_TIMEOUT,
            departed: DepartureFlag::default(),
        });
        assert_eq!(
            prompt
                .lines()
                .filter(|line| line.starts_with("Device"))
                .count(),
            1
        );
        assert_eq!(
            prompt
                .lines()
                .filter(|line| line.starts_with("Address"))
                .count(),
            1
        );
        assert_eq!(
            prompt
                .lines()
                .filter(|line| line.starts_with("Approve this phone? [y/N]"))
                .count(),
            1
        );
        assert!(prompt.ends_with("Approve this phone? [y/N] "));
        assert!(!prompt.contains('\u{1b}'));
        assert!(!prompt.contains('\r'));
        assert!(prompt.contains("..."));
        assert!(!prompt.contains(&"A".repeat(70)));
        assert_lines_within_width(&prompt);
    }

    #[test]
    fn approval_request_handles_missing_address_and_empty_scopes() {
        let prompt = format_approval_request(&ApprovalRequest {
            device_name: "Test Phone".to_string(),
            scopes: vec![],
            remote_addr: None,
            kind: ClientKind::Native,
            replaces: None,
            deadline: Instant::now() + APPROVAL_TIMEOUT,
            departed: DepartureFlag::default(),
        });
        assert!(prompt.contains("unknown address"));
        assert!(prompt.contains("Requested access  None"));

        let unspecified = format_approval_request(&ApprovalRequest {
            device_name: "Old Phone".to_string(),
            scopes: vec![Scope::Unspecified],
            remote_addr: Some("10.0.0.5:1234".to_string()),
            kind: ClientKind::Native,
            replaces: None,
            deadline: Instant::now() + APPROVAL_TIMEOUT,
            departed: DepartureFlag::default(),
        });
        assert!(unspecified.contains("Unspecified access"));
    }

    #[test]
    fn browser_approval_request_says_so_and_warns_about_identity() {
        let prompt = format_approval_request(&ApprovalRequest {
            device_name: "Laptop".to_string(),
            scopes: vec![Scope::UsageRead],
            remote_addr: Some("10.0.0.7:4000".to_string()),
            kind: ClientKind::Browser,
            replaces: None,
            deadline: Instant::now() + APPROVAL_TIMEOUT,
            departed: DepartureFlag::default(),
        });
        assert!(prompt.contains("A BROWSER ASKS TO PAIR"));
        assert!(prompt.contains("Browsers cannot check this PC's identity."));
        assert!(prompt.contains("Approve this browser? [y/N]"));
        assert!(!prompt.contains("Approve this phone?"));
        for line in prompt.lines() {
            assert!(line.chars().count() <= LINE_WIDTH, "too wide: {line}");
        }
    }

    #[test]
    fn approval_answers_default_to_deny() {
        assert!(parse_approval_answer("y\n"));
        assert!(parse_approval_answer("Y\n"));
        assert!(parse_approval_answer("yes\n"));
        assert!(parse_approval_answer("  YeS  \n"));
        assert!(!parse_approval_answer("\n"));
        assert!(!parse_approval_answer("n\n"));
        assert!(!parse_approval_answer("no\n"));
        assert!(!parse_approval_answer("yep\n"));
        assert!(!parse_approval_answer("yes please\n"));
        assert!(!parse_approval_answer(""));
    }

    #[test]
    fn macros_template_points_to_the_example_and_starts_empty() {
        assert!(STARTER_TEMPLATE.contains("See examples/macros.example.toml"));
        assert!(STARTER_TEMPLATE.contains("DrawerDeck"));
        assert!(!STARTER_TEMPLATE.contains("Open Deck"));
        assert!(!STARTER_TEMPLATE.contains("[[macros]]"));
    }
}
