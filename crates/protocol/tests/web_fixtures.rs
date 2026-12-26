//! Golden fixtures for the browser client's protobuf codec and signing transcripts.
//!
//! `web/test/fixtures/*.hex` holds prost's encoding of representative envelopes and
//! `web/test/fixtures/transcripts.json` holds the signing transcripts for fixed inputs. The Node
//! tests in `web/test/core` decode and re-encode the fixtures and rebuild the transcripts.
//!
//! Regenerate after a wire change with:
//! `UPDATE_WEB_FIXTURES=1 cargo test -p deck-protocol --test web_fixtures`

use deck_protocol::*;
use prost::Message;
use std::fs;
use std::path::{Path, PathBuf};

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/test/fixtures")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[(n >> 6) as usize & 63] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[n as usize & 63] as char);
        }
    }
    out
}

/// Same layout as `pairing_signing_bytes` in `crates/host/src/pairing.rs`.
fn pairing_transcript(token: &str, server_nonce: &[u8], spki: &[u8]) -> String {
    format!(
        "deck-pair-v1\n{token}\n{}\n{}",
        hex(server_nonce),
        base64url(spki)
    )
}

/// Same layout as `auth_signing_bytes` in `crates/host/src/pairing.rs`.
fn auth_transcript(device_id: &str, server_nonce: &[u8], client_nonce: &[u8]) -> String {
    format!(
        "deck-auth-v1\n{device_id}\n{}\n{}",
        hex(server_nonce),
        hex(client_nonce)
    )
}

fn json_string(value: &str) -> String {
    let escaped = value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n");
    format!("\"{escaped}\"")
}

fn transcripts_json() -> String {
    let token = "tok123";
    let server_nonce = [0u8; 32];
    let spki = b"hello";
    let device_id = "dev-123";
    let client_nonce = [0xffu8; 32];
    let pairing = pairing_transcript(token, &server_nonce, spki);
    let auth = auth_transcript(device_id, &server_nonce, &client_nonce);
    format!(
        "{{\n  \"pairing\": {{\n    \"token\": {},\n    \"serverNonceHex\": {},\n    \"publicKeySpkiHex\": {},\n    \"expected\": {}\n  }},\n  \"auth\": {{\n    \"deviceId\": {},\n    \"serverNonceHex\": {},\n    \"clientNonceHex\": {},\n    \"expected\": {}\n  }}\n}}\n",
        json_string(token),
        json_string(&hex(&server_nonce)),
        json_string(&hex(spki)),
        json_string(&pairing),
        json_string(device_id),
        json_string(&hex(&server_nonce)),
        json_string(&hex(&client_nonce)),
        json_string(&auth),
    )
}

fn envelope(body: envelope::Body) -> Envelope {
    Envelope {
        protocol_version: PROTOCOL_VERSION,
        body: Some(body),
    }
}

fn request(id: u64, body: request::Body) -> Envelope {
    envelope(envelope::Body::Request(Request {
        id,
        body: Some(body),
    }))
}

fn response(id: u64, result: response::Result) -> Envelope {
    envelope(envelope::Body::Response(Response {
        id,
        ok: true,
        error: None,
        result: Some(result),
    }))
}

fn event(body: event::Body) -> Envelope {
    envelope(envelope::Body::Event(Event { body: Some(body) }))
}

fn input(body: input_event::Body) -> Envelope {
    envelope(envelope::Body::Input(InputEvent { body: Some(body) }))
}

fn all_scopes() -> Vec<i32> {
    vec![
        Scope::UsageRead as i32,
        Scope::SystemRead as i32,
        Scope::MacrosRead as i32,
        Scope::MacrosRun as i32,
        Scope::InputControl as i32,
    ]
}

fn fixture_set() -> Vec<(&'static str, Envelope)> {
    let nonce: Vec<u8> = (0u8..32).collect();
    let signature: Vec<u8> = (0u8..64).map(|i| i.wrapping_mul(3)).collect();
    let spki: Vec<u8> = (0u8..91).collect();
    let png: Vec<u8> = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]
        .into_iter()
        .chain(0u8..24)
        .collect();

    vec![
        (
            "server-hello",
            envelope(envelope::Body::ServerHello(ServerHello {
                protocol_version: PROTOCOL_VERSION,
                host_id: "host-123".into(),
                host_name: "Studio PC".into(),
                server_nonce: nonce.clone(),
                server_time_ms: 1_800_000_000_000,
            })),
        ),
        (
            "pair-request",
            envelope(envelope::Body::PairRequest(PairRequest {
                token: "ab".repeat(32),
                device_name: "Browser on iPhone".into(),
                device_public_key: spki,
                signature: signature.clone(),
                requested_scopes: all_scopes(),
            })),
        ),
        (
            "pair-pending",
            envelope(envelope::Body::PairPending(PairPending {})),
        ),
        (
            "pair-decision-accepted",
            envelope(envelope::Body::PairDecision(PairDecision {
                accepted: true,
                device_id: "6f1d2c9e-8a4b-4c3d-9e2f-1a2b3c4d5e6f".into(),
                granted_scopes: vec![Scope::UsageRead as i32, Scope::SystemRead as i32],
                reason: String::new(),
            })),
        ),
        (
            "pair-decision-denied",
            envelope(envelope::Body::PairDecision(PairDecision {
                accepted: false,
                device_id: String::new(),
                granted_scopes: Vec::new(),
                reason: "Denied on host".into(),
            })),
        ),
        (
            "client-auth",
            envelope(envelope::Body::ClientAuth(ClientAuth {
                device_id: "6f1d2c9e-8a4b-4c3d-9e2f-1a2b3c4d5e6f".into(),
                client_nonce: vec![0xcd; 32],
                signature: signature.clone(),
            })),
        ),
        (
            "auth-result-ok",
            envelope(envelope::Body::AuthResult(AuthResult {
                ok: true,
                granted_scopes: all_scopes(),
                reason: String::new(),
                server_time_ms: 1_800_000_000_500,
            })),
        ),
        (
            "auth-result-failed",
            envelope(envelope::Body::AuthResult(AuthResult {
                ok: false,
                granted_scopes: Vec::new(),
                reason: "Authentication failed".into(),
                server_time_ms: 1_800_000_000_900,
            })),
        ),
        (
            "request-watch-usage",
            request(
                1,
                request::Body::Watch(WatchRequest {
                    stream: Stream::Usage as i32,
                }),
            ),
        ),
        (
            "request-unwatch-media",
            request(
                2,
                request::Body::Unwatch(UnwatchRequest {
                    stream: Stream::Media as i32,
                }),
            ),
        ),
        (
            "request-refresh-usage",
            request(
                3,
                request::Body::RefreshUsage(RefreshUsageRequest {
                    provider_id: "claude".into(),
                }),
            ),
        ),
        (
            "request-refresh-all",
            request(
                4,
                request::Body::RefreshUsage(RefreshUsageRequest {
                    provider_id: String::new(),
                }),
            ),
        ),
        (
            "request-run-macro",
            request(
                5,
                request::Body::RunMacro(RunMacroRequest {
                    macro_id: "open-docs".into(),
                    confirm_acknowledged: true,
                }),
            ),
        ),
        (
            "request-ping",
            request(
                6,
                request::Body::Ping(PingRequest {
                    client_time_ms: 1_800_000_123_456,
                }),
            ),
        ),
        (
            "request-media-seek",
            request(
                7,
                request::Body::MediaControl(MediaControlRequest {
                    action: MediaAction::SeekBy as i32,
                    player_id: "spotify".into(),
                    seek_offset_ms: -15_000,
                    ..Default::default()
                }),
            ),
        ),
        (
            "request-media-volume",
            request(
                8,
                request::Body::MediaControl(MediaControlRequest {
                    action: MediaAction::SetVolume as i32,
                    volume: 0.35,
                    ..Default::default()
                }),
            ),
        ),
        (
            "request-media-repeat",
            request(
                9,
                request::Body::MediaControl(MediaControlRequest {
                    action: MediaAction::SetRepeat as i32,
                    player_id: "spotify".into(),
                    repeat: RepeatMode::All as i32,
                    ..Default::default()
                }),
            ),
        ),
        (
            "request-media-mute",
            request(
                10,
                request::Body::MediaControl(MediaControlRequest {
                    action: MediaAction::SetMute as i32,
                    flag: true,
                    ..Default::default()
                }),
            ),
        ),
        (
            "request-media-artwork",
            request(
                11,
                request::Body::GetMediaArtwork(GetMediaArtworkRequest {
                    artwork_id: "0123456789abcdef".into(),
                }),
            ),
        ),
        (
            "request-macro-icon",
            request(
                12,
                request::Body::GetMacroIcon(GetMacroIconRequest {
                    macro_id: "open-docs".into(),
                }),
            ),
        ),
        ("response-ack", response(1, response::Result::Ack(Ack {}))),
        (
            "response-pong-large",
            response(
                6,
                response::Result::Pong(Pong {
                    client_time_ms: 1_800_000_123_456,
                    server_time_ms: (1u64 << 60) | 3,
                }),
            ),
        ),
        (
            "response-run-ack",
            response(
                5,
                response::Result::RunAck(MacroRunAck {
                    run_id: "3f2a8c1e-0000-4000-8000-000000000001".into(),
                }),
            ),
        ),
        (
            "response-media-artwork",
            response(
                11,
                response::Result::MediaArtwork(MediaArtwork {
                    artwork_id: "0123456789abcdef".into(),
                    mime_type: "image/png".into(),
                    data: png.clone(),
                }),
            ),
        ),
        (
            "response-macro-icon",
            response(
                12,
                response::Result::MacroIcon(MacroIcon {
                    mime_type: "image/png".into(),
                    data: png.clone(),
                }),
            ),
        ),
        (
            "response-error",
            envelope(envelope::Body::Response(Response {
                id: 3,
                ok: false,
                error: Some(ProtocolError {
                    code: "RATE_LIMITED".into(),
                    message: "Refresh rate limited; try again in 42s.".into(),
                    retryable: true,
                }),
                result: None,
            })),
        ),
        (
            "event-usage",
            event(event::Body::Usage(UsageSnapshot {
                fetched_at_ms: 1_800_000_000_000,
                providers: vec![
                    ProviderUsage {
                        id: "claude".into(),
                        display_name: "Claude".into(),
                        state: UsageState::Ok as i32,
                        message: String::new(),
                        groups: vec![UsageGroup {
                            id: "plan".into(),
                            label: "Plan".into(),
                            windows: vec![UsageWindow {
                                id: "five_hour".into(),
                                label: "5-hour".into(),
                                kind: WindowKind::FiveHour as i32,
                                used_percent: 42.5,
                                resets_at_ms: 1_800_003_600_000,
                                status: WindowStatus::Ok as i32,
                            }],
                        }],
                        updated_at_ms: 1_800_000_000_000,
                        next_refresh_at_ms: 1_800_000_300_000,
                        plan: "Pro".into(),
                    },
                    ProviderUsage {
                        id: "opencode".into(),
                        display_name: "OpenCode Go".into(),
                        state: UsageState::Stale as i32,
                        message: "Showing the last reading.".into(),
                        groups: Vec::new(),
                        updated_at_ms: 0,
                        next_refresh_at_ms: 0,
                        plan: String::new(),
                    },
                ],
            })),
        ),
        (
            "event-system",
            event(event::Body::System(SystemSnapshot {
                timestamp_ms: 1_800_000_000_000,
                hostname: "studio-pc".into(),
                os_name: "Linux".into(),
                uptime_secs: 3600,
                cpu_usage_percent: 12.5,
                memory_used_bytes: 4_000_000_000,
                memory_total_bytes: 16_000_000_000,
                gpu_usage_percent: Some(0.0),
                gpu_memory_used_bytes: None,
                gpu_memory_total_bytes: None,
                net_rx_bytes_per_sec: 1200.0,
                net_tx_bytes_per_sec: 300.5,
                sensors: vec![HardwareSensor {
                    id: "cpu-temp".into(),
                    label: "CPU".into(),
                    group: "CPU".into(),
                    kind: SensorKind::TemperatureC as i32,
                    value: 55.0,
                }],
                disks: vec![DiskUsage {
                    mount: "/".into(),
                    total_bytes: 500_000_000_000,
                    used_bytes: 120_000_000_000,
                }],
                wake_targets: vec![WakeTarget {
                    mac: "02:11:22:33:44:55".into(),
                    broadcast: "192.168.1.255".into(),
                }],
                power: None,
            })),
        ),
        (
            "event-system-power",
            event(event::Body::System(SystemSnapshot {
                timestamp_ms: 1_800_000_000_000,
                hostname: "laptop".into(),
                os_name: "Linux".into(),
                power: Some(PowerReadings {
                    processor_watts: Some(14.5),
                    graphics_watts: None,
                    graphics_asleep: true,
                    battery: Some(BatteryReading {
                        percent: 62.0,
                        state: BatteryState::Discharging as i32,
                        watts: Some(18.25),
                        seconds_left: Some(4_800),
                        health_percent: Some(88.0),
                    }),
                }),
                ..SystemSnapshot::default()
            })),
        ),
        (
            "event-macro-list",
            event(event::Body::MacroList(MacroList {
                macros: vec![
                    Macro {
                        id: "open-docs".into(),
                        label: "Open docs".into(),
                        description: String::new(),
                        group: "Work".into(),
                        icon: "D".into(),
                        color: "#5EEAD4".into(),
                        confirm: false,
                        icon_hash: "0123456789abcdef".into(),
                        ..Macro::default()
                    },
                    Macro {
                        id: "restart".into(),
                        label: "Restart".into(),
                        description: "Restarts the PC".into(),
                        group: String::new(),
                        icon: "R".into(),
                        color: "#F87171".into(),
                        confirm: true,
                        ..Macro::default()
                    },
                ],
                runs: vec![MacroRun {
                    run_id: "run-1".into(),
                    macro_id: "open-docs".into(),
                    macro_label: "Open docs".into(),
                    state: MacroRunState::Succeeded as i32,
                    exit_code: Some(0),
                    started_at_ms: 1000,
                    finished_at_ms: 2000,
                    output_tail: "[stdout]\nok".into(),
                    error: String::new(),
                    stopped: false,
                }],
                states: Vec::new(),
            })),
        ),
        (
            "request-stop-macro",
            request(
                40,
                request::Body::StopMacro(StopMacroRequest {
                    macro_id: "backup".into(),
                }),
            ),
        ),
        (
            "request-hold-keys",
            request(
                41,
                request::Body::HoldKeys(HoldKeysRequest {
                    macro_id: "talk".into(),
                    again: true,
                }),
            ),
        ),
        (
            "request-release-keys",
            request(
                42,
                request::Body::ReleaseKeys(ReleaseKeysRequest {
                    macro_id: "talk".into(),
                }),
            ),
        ),
        (
            "event-macro-stop-and-hold",
            event(event::Body::MacroList(MacroList {
                macros: vec![
                    Macro {
                        id: "talk".into(),
                        label: "Talk".into(),
                        holds_keys: true,
                        ..Macro::default()
                    },
                    Macro {
                        id: "backup".into(),
                        label: "Back up".into(),
                        stoppable: true,
                        ..Macro::default()
                    },
                ],
                runs: vec![MacroRun {
                    run_id: "run-2".into(),
                    macro_id: "backup".into(),
                    state: MacroRunState::Failed as i32,
                    started_at_ms: 1000,
                    finished_at_ms: 2000,
                    error: "Stopped".into(),
                    stopped: true,
                    ..MacroRun::default()
                }],
                states: Vec::new(),
            })),
        ),
        (
            "event-macro-states",
            event(event::Body::MacroList(MacroList {
                macros: vec![Macro {
                    id: "mic".into(),
                    label: "Mic".into(),
                    icon: ":microphone".into(),
                    color: "#4FD69A".into(),
                    is_switch: true,
                    on_word: "On".into(),
                    off_word: "Muted".into(),
                    warn_when_off: true,
                    ..Macro::default()
                }],
                runs: Vec::new(),
                states: vec![
                    MacroState {
                        macro_id: "mic".into(),
                        state: SwitchState::Off as i32,
                        since_ms: 1_800_000_000_000,
                        closed_at_ms: 0,
                        opening: false,
                        value: None,
                        chosen: None,
                        gone: Vec::new(),
                    },
                    MacroState {
                        macro_id: "browser".into(),
                        state: SwitchState::Off as i32,
                        since_ms: 1_800_000_060_000,
                        closed_at_ms: 1_800_000_060_000,
                        opening: false,
                        value: None,
                        chosen: None,
                        gone: Vec::new(),
                    },
                    MacroState {
                        macro_id: "notes".into(),
                        ..MacroState::default()
                    },
                ],
            })),
        ),
        (
            "event-media",
            event(event::Body::Media(MediaSnapshot {
                timestamp_ms: 1_800_000_000_000,
                available: true,
                unavailable_reason: String::new(),
                players: vec![MediaPlayer {
                    id: "spotify".into(),
                    name: "Spotify".into(),
                    state: PlaybackState::Playing as i32,
                }],
                active_player_id: "spotify".into(),
                title: "Night Drive".into(),
                artist: "Deck".into(),
                album: "Demo".into(),
                artwork_id: "0123456789abcdef".into(),
                state: PlaybackState::Playing as i32,
                position_ms: 61_000,
                duration_ms: 215_000,
                position_updated_at_ms: 1_800_000_000_000,
                can_control: true,
                can_seek: true,
                can_next: true,
                can_previous: true,
                can_shuffle: true,
                can_repeat: true,
                shuffle: false,
                repeat: RepeatMode::All as i32,
                volume: Some(0.5),
                muted: Some(false),
            })),
        ),
        (
            "event-host-config",
            event(event::Body::HostConfig(HostConfig {
                revision: 3,
                pages: [
                    ("usage", true),
                    ("system", true),
                    ("macros", true),
                    ("media", true),
                    ("keyboard", false),
                    ("touchpad", true),
                ]
                .into_iter()
                .map(|(id, enabled)| PageConfig {
                    id: id.into(),
                    enabled,
                })
                .collect(),
            })),
        ),
        (
            "input-key-chord",
            input(input_event::Body::KeyChord(KeyChord {
                modifiers: vec![Modifier::Ctrl as i32, Modifier::Shift as i32],
                key: "c".into(),
            })),
        ),
        (
            "input-pointer-move",
            input(input_event::Body::PointerMove(PointerMove {
                dx: -4,
                dy: 7,
            })),
        ),
        (
            "input-text",
            input(input_event::Body::TextInput(TextInput {
                text: "hello, Deck \u{2713}".into(),
            })),
        ),
        (
            "input-pointer-button",
            input(input_event::Body::PointerButton(PointerButton {
                button: MouseButton::Left as i32,
                pressed: true,
            })),
        ),
    ]
}

#[test]
fn web_fixtures_match_prost_encoding() {
    let dir = fixtures_dir();
    let update = std::env::var_os("UPDATE_WEB_FIXTURES").is_some();
    let fixtures = fixture_set();

    if update {
        fs::create_dir_all(&dir).expect("create fixtures dir");
    }

    let mut names: Vec<String> = Vec::new();
    for (name, envelope) in &fixtures {
        let bytes = envelope.encode_to_vec();
        let text = format!("{}\n", hex(&bytes));
        let decoded = Envelope::decode(bytes.as_slice()).expect("fixture decodes");
        assert_eq!(&decoded, envelope, "fixture {name} does not round trip");

        let path = dir.join(format!("{name}.hex"));
        if update {
            fs::write(&path, &text).expect("write fixture");
        } else {
            let committed = fs::read_to_string(&path).unwrap_or_else(|_| {
                panic!(
                    "missing {}; run UPDATE_WEB_FIXTURES=1 cargo test -p deck-protocol --test web_fixtures",
                    path.display()
                )
            });
            assert_eq!(
                committed, text,
                "fixture {name} is stale; run UPDATE_WEB_FIXTURES=1 cargo test -p deck-protocol --test web_fixtures"
            );
        }
        names.push(format!("{name}.hex"));
    }

    let transcripts = transcripts_json();
    let transcript_path = dir.join("transcripts.json");
    if update {
        fs::write(&transcript_path, &transcripts).expect("write transcripts");
    } else {
        let committed = fs::read_to_string(&transcript_path).expect("transcripts.json committed");
        assert_eq!(committed, transcripts, "transcripts.json is stale");
    }

    let mut on_disk: Vec<String> = fs::read_dir(&dir)
        .expect("fixtures dir exists")
        .filter_map(|entry| {
            entry
                .ok()
                .map(|e| e.file_name().to_string_lossy().into_owned())
        })
        .filter(|name| name.ends_with(".hex"))
        .collect();
    on_disk.sort();
    names.sort();
    if update {
        for stale in on_disk.iter().filter(|name| !names.contains(name)) {
            fs::remove_file(dir.join(stale)).expect("remove stale fixture");
        }
    } else {
        assert_eq!(on_disk, names, "fixture files and the fixture set differ");
    }
}

#[test]
fn transcript_vectors_match_host_layout() {
    // These vectors are the ones `crates/host/tests/pairing_core.rs` checks against the host.
    assert_eq!(
        pairing_transcript("tok123", &[0u8; 32], b"hello"),
        "deck-pair-v1\ntok123\n0000000000000000000000000000000000000000000000000000000000000000\naGVsbG8"
    );
    assert_eq!(
        auth_transcript("dev-123", &[0u8; 32], &[0xffu8; 32]),
        "deck-auth-v1\ndev-123\n0000000000000000000000000000000000000000000000000000000000000000\nffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff"
    );
}
