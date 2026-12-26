use std::sync::Arc;

#[cfg(not(any(windows, target_os = "linux")))]
use deck_host::input::platform_sink;
use deck_host::input::{
    Desktop, InputCall, InputController, InputError, InputSink, MockInputSink,
    UnsupportedInputSink, validate_key, validate_text,
};
use deck_protocol::{
    DesktopAction, DesktopActionKind, InputEvent, KeyChord, Modifier, MouseButton, PointerButton,
    PointerMove, PointerScroll, TextInput, input_event,
};

fn event(body: input_event::Body) -> InputEvent {
    InputEvent { body: Some(body) }
}

fn controller() -> (InputController, Arc<MockInputSink>) {
    let mock = Arc::new(MockInputSink::default());
    let controller = InputController::new(mock.clone());
    (controller, mock)
}

#[test]
fn controller_dispatches_every_input_kind_in_order() {
    let (controller, mock) = controller();

    controller
        .handle(&event(input_event::Body::PointerMove(PointerMove {
            dx: -12,
            dy: 34,
        })))
        .unwrap();
    controller
        .handle(&event(input_event::Body::PointerButton(PointerButton {
            button: MouseButton::Left as i32,
            pressed: true,
        })))
        .unwrap();
    controller
        .handle(&event(input_event::Body::PointerButton(PointerButton {
            button: MouseButton::Right as i32,
            pressed: false,
        })))
        .unwrap();
    controller
        .handle(&event(input_event::Body::PointerButton(PointerButton {
            button: MouseButton::Middle as i32,
            pressed: true,
        })))
        .unwrap();
    controller
        .handle(&event(input_event::Body::PointerScroll(PointerScroll {
            dx: 2,
            dy: -3,
        })))
        .unwrap();
    controller
        .handle(&event(input_event::Body::KeyChord(KeyChord {
            modifiers: vec![Modifier::Ctrl as i32, Modifier::Shift as i32],
            key: "a".to_string(),
        })))
        .unwrap();
    controller
        .handle(&event(input_event::Body::TextInput(TextInput {
            text: "héllo, 世界".to_string(),
        })))
        .unwrap();

    assert_eq!(
        mock.calls(),
        vec![
            InputCall::PointerMove(-12, 34),
            InputCall::PointerButton(1, true),
            InputCall::PointerButton(2, false),
            InputCall::PointerButton(3, true),
            InputCall::PointerScroll(2, -3),
            InputCall::KeyChord(vec![1, 3], "a".to_string()),
            InputCall::Text("héllo, 世界".to_string()),
        ]
    );
}

#[test]
fn controller_accepts_boundary_chords_and_text() {
    let (controller, mock) = controller();

    let modifiers = vec![
        Modifier::Ctrl as i32,
        Modifier::Alt as i32,
        Modifier::Shift as i32,
        Modifier::Meta as i32,
    ];
    controller
        .handle(&event(input_event::Body::KeyChord(KeyChord {
            modifiers: modifiers.clone(),
            key: "f12".to_string(),
        })))
        .unwrap();

    let max_text = "a".repeat(4096);
    controller
        .handle(&event(input_event::Body::TextInput(TextInput {
            text: max_text.clone(),
        })))
        .unwrap();

    // 2048 two-byte characters are exactly 4096 UTF-8 bytes.
    let multibyte = "é".repeat(2048);
    controller
        .handle(&event(input_event::Body::TextInput(TextInput {
            text: multibyte.clone(),
        })))
        .unwrap();

    assert_eq!(
        mock.calls(),
        vec![
            InputCall::KeyChord(vec![1, 2, 3, 4], "f12".to_string()),
            InputCall::Text(max_text),
            InputCall::Text(multibyte),
        ]
    );
}

#[test]
fn mock_sink_records_and_clears_direct_calls() {
    let sink = MockInputSink::new();
    sink.pointer_move(1, 2).unwrap();
    sink.pointer_button(MouseButton::Right, true).unwrap();
    sink.pointer_scroll(-4, 5).unwrap();
    sink.key_chord(&[Modifier::Alt, Modifier::Meta], "left")
        .unwrap();
    sink.text("typed").unwrap();

    assert_eq!(
        sink.calls(),
        vec![
            InputCall::PointerMove(1, 2),
            InputCall::PointerButton(2, true),
            InputCall::PointerScroll(-4, 5),
            InputCall::KeyChord(vec![2, 4], "left".to_string()),
            InputCall::Text("typed".to_string()),
        ]
    );

    sink.clear();
    assert!(sink.calls().is_empty());
}

#[test]
fn missing_body_is_rejected_without_dispatch() {
    let (controller, mock) = controller();
    let result = controller.handle(&InputEvent { body: None });
    assert!(matches!(result, Err(InputError::InvalidEvent(_))));
    assert!(mock.calls().is_empty());
}

#[test]
fn invalid_pointer_buttons_are_rejected_without_dispatch() {
    let (controller, mock) = controller();
    for button in [MouseButton::Unspecified as i32, 99, -1] {
        let result = controller.handle(&event(input_event::Body::PointerButton(PointerButton {
            button,
            pressed: true,
        })));
        assert!(
            matches!(result, Err(InputError::InvalidEvent(_))),
            "button {button} should be rejected"
        );
    }
    assert!(mock.calls().is_empty());
}

#[test]
fn invalid_modifiers_are_rejected_without_dispatch() {
    let (controller, mock) = controller();
    for modifiers in [
        vec![Modifier::Unspecified as i32],
        vec![Modifier::Ctrl as i32, 99],
        vec![-1],
    ] {
        let result = controller.handle(&event(input_event::Body::KeyChord(KeyChord {
            modifiers,
            key: "a".to_string(),
        })));
        assert!(matches!(result, Err(InputError::InvalidKey(_))));
    }
    assert!(mock.calls().is_empty());
}

#[test]
fn invalid_keys_are_rejected_without_dispatch() {
    let (controller, mock) = controller();
    for key in [
        "", "A", "F1", "ab", "f13", "ctrl", "page-up", "!", "é", "enter ",
    ] {
        let result = controller.handle(&event(input_event::Body::KeyChord(KeyChord {
            modifiers: vec![Modifier::Ctrl as i32],
            key: key.to_string(),
        })));
        assert!(
            matches!(result, Err(InputError::InvalidKey(_))),
            "key {key:?} should be rejected"
        );
    }
    assert!(mock.calls().is_empty());
}

#[test]
fn invalid_text_is_rejected_without_dispatch_and_errors_do_not_echo_text() {
    let (controller, mock) = controller();

    let empty = controller.handle(&event(input_event::Body::TextInput(TextInput {
        text: String::new(),
    })));
    assert!(matches!(empty, Err(InputError::InvalidText(_))));

    let secret = "s3cr3t".repeat(700); // 4200 bytes, > 4096
    assert!(secret.len() > 4096);
    let oversized = controller.handle(&event(input_event::Body::TextInput(TextInput {
        text: secret.clone(),
    })));
    match oversized {
        Err(InputError::InvalidText(message)) => {
            assert!(!message.contains("s3cr3t"));
        }
        other => panic!("expected InvalidText, got {other:?}"),
    }

    // 2049 two-byte characters are 4098 bytes, over the byte limit.
    let multibyte_oversized = "é".repeat(2049);
    let result = controller.handle(&event(input_event::Body::TextInput(TextInput {
        text: multibyte_oversized,
    })));
    assert!(matches!(result, Err(InputError::InvalidText(_))));

    assert!(mock.calls().is_empty());
}

#[test]
fn validate_key_covers_the_contract_set() {
    for key in [
        "a",
        "m",
        "z",
        "0",
        "5",
        "9",
        "enter",
        "escape",
        "tab",
        "backspace",
        "delete",
        "insert",
        "home",
        "end",
        "page_up",
        "page_down",
        "up",
        "down",
        "left",
        "right",
        "space",
        "f1",
        "f2",
        "f3",
        "f4",
        "f5",
        "f6",
        "f7",
        "f8",
        "f9",
        "f10",
        "f11",
        "f12",
        "volume_up",
        "volume_down",
        "mute",
        "play_pause",
        "next_track",
        "prev_track",
        "stop_media",
    ] {
        assert!(validate_key(key), "{key:?} should be valid");
    }

    for key in [
        "",
        "A",
        "M",
        "Z",
        "f13",
        "f0",
        "F1",
        "aa",
        "00",
        "page up",
        "page-down",
        "esc",
        "return",
        "spacebar",
        "ctrl",
        "alt",
        "shift",
        "meta",
        "a ",
        " a",
        ".",
        "/",
        "F12",
        "volume",
        "VOLUME_UP",
        "play",
        "media_play",
        "stop",
    ] {
        assert!(!validate_key(key), "{key:?} should be invalid");
    }
}

#[test]
fn validate_text_checks_utf8_byte_length() {
    assert!(validate_text("a").is_ok());
    assert!(validate_text(&"a".repeat(4096)).is_ok());
    assert!(validate_text(&"é".repeat(2048)).is_ok());
    assert!(matches!(validate_text(""), Err(InputError::InvalidText(_))));
    assert!(matches!(
        validate_text(&"a".repeat(4097)),
        Err(InputError::InvalidText(_))
    ));
    assert!(matches!(
        validate_text(&"é".repeat(2049)),
        Err(InputError::InvalidText(_))
    ));
}

#[cfg(not(any(windows, target_os = "linux")))]
#[test]
fn platform_sink_is_unsupported_on_other_platforms() {
    let sink = platform_sink();
    assert_unsupported_sink(sink.as_ref());
}

#[test]
fn unsupported_sink_rejects_every_call() {
    assert_unsupported_sink(&UnsupportedInputSink);
}

fn assert_unsupported_sink(sink: &dyn InputSink) {
    assert!(matches!(
        sink.pointer_move(1, 2),
        Err(InputError::Unsupported(_))
    ));
    assert!(matches!(
        sink.pointer_button(MouseButton::Left, true),
        Err(InputError::Unsupported(_))
    ));
    assert!(matches!(
        sink.pointer_scroll(0, 1),
        Err(InputError::Unsupported(_))
    ));
    assert!(matches!(
        sink.key_chord(&[Modifier::Ctrl], "a"),
        Err(InputError::Unsupported(_))
    ));
    assert!(matches!(
        sink.text("hello"),
        Err(InputError::Unsupported(_))
    ));
}

#[cfg(not(any(windows, target_os = "linux")))]
#[test]
fn controller_with_platform_sink_returns_unsupported_after_validation() {
    let controller = InputController::new(platform_sink());

    assert!(matches!(
        controller.handle(&event(input_event::Body::PointerMove(PointerMove {
            dx: 3,
            dy: 4,
        }))),
        Err(InputError::Unsupported(_))
    ));
    assert!(matches!(
        controller.handle(&event(input_event::Body::PointerButton(PointerButton {
            button: MouseButton::Left as i32,
            pressed: false,
        }))),
        Err(InputError::Unsupported(_))
    ));
    assert!(matches!(
        controller.handle(&event(input_event::Body::PointerScroll(PointerScroll {
            dx: 1,
            dy: 2,
        }))),
        Err(InputError::Unsupported(_))
    ));
    assert!(matches!(
        controller.handle(&event(input_event::Body::KeyChord(KeyChord {
            modifiers: vec![Modifier::Ctrl as i32],
            key: "a".to_string(),
        }))),
        Err(InputError::Unsupported(_))
    ));
    assert!(matches!(
        controller.handle(&event(input_event::Body::TextInput(TextInput {
            text: "hello".to_string(),
        }))),
        Err(InputError::Unsupported(_))
    ));

    // Validation still runs before the unsupported sink is called.
    assert!(matches!(
        controller.handle(&event(input_event::Body::KeyChord(KeyChord {
            modifiers: vec![],
            key: "F1".to_string(),
        }))),
        Err(InputError::InvalidKey(_))
    ));
    assert!(matches!(
        controller.handle(&event(input_event::Body::TextInput(TextInput {
            text: String::new(),
        }))),
        Err(InputError::InvalidText(_))
    ));
}

/// Records the desktop actions it is asked for, and presses nothing.
#[derive(Default)]
struct RecordingDesktop {
    asked: std::sync::Mutex<Vec<DesktopActionKind>>,
}

impl Desktop for RecordingDesktop {
    fn perform(&self, action: DesktopActionKind, _keys: InputController) -> Result<(), InputError> {
        self.asked.lock().unwrap().push(action);
        Ok(())
    }
}

fn desktop_action(action: DesktopActionKind) -> InputEvent {
    event(input_event::Body::DesktopAction(DesktopAction {
        action: action as i32,
    }))
}

#[test]
fn a_desktop_action_goes_to_the_desktop_with_its_kind() {
    let (controller, mock) = controller();
    let desktop = Arc::new(RecordingDesktop::default());
    let controller = controller.with_desktop(desktop.clone());

    controller
        .handle(&desktop_action(DesktopActionKind::ShowDesktop))
        .unwrap();
    controller
        .handle(&desktop_action(DesktopActionKind::SwitchPrograms))
        .unwrap();

    assert_eq!(
        *desktop.asked.lock().unwrap(),
        [
            DesktopActionKind::ShowDesktop,
            DesktopActionKind::SwitchPrograms
        ]
    );
    assert!(mock.calls().is_empty(), "the desktop presses its own keys");
}

#[test]
fn an_unspecified_or_unknown_desktop_action_is_invalid() {
    let (controller, _mock) = controller();
    let desktop = Arc::new(RecordingDesktop::default());
    let controller = controller.with_desktop(desktop.clone());

    assert!(matches!(
        controller.handle(&desktop_action(DesktopActionKind::Unspecified)),
        Err(InputError::InvalidEvent(_))
    ));
    assert!(matches!(
        controller.handle(&event(input_event::Body::DesktopAction(DesktopAction {
            action: 99,
        }))),
        Err(InputError::InvalidEvent(_))
    ));
    assert!(desktop.asked.lock().unwrap().is_empty());
}

#[test]
fn without_a_desktop_an_action_is_unsupported() {
    let (controller, mock) = controller();
    assert!(matches!(
        controller.handle(&desktop_action(DesktopActionKind::AllWindows)),
        Err(InputError::Unsupported(_))
    ));
    assert!(mock.calls().is_empty());
}

#[test]
fn a_modifier_is_pressed_alone_and_let_go() {
    let (controller, mock) = controller();
    controller.press_modifier(Modifier::Meta).unwrap();
    assert_eq!(
        mock.calls(),
        [
            InputCall::Keys(vec![Modifier::Meta as i32], None, true),
            InputCall::Keys(vec![Modifier::Meta as i32], None, false),
        ]
    );
    assert!(matches!(
        controller.press_modifier(Modifier::Unspecified),
        Err(InputError::InvalidKey(_))
    ));
}
