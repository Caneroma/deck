//! The keyboard once through everything: six buttons of six kinds are made, one
//! is changed, the deck is sorted and one button is deleted, with no mouse.
//! Four tiles in a row.

use super::*;

/// N opens the way, the search finds the thing, Enter takes it, Enter adds it.
fn make(screen: &mut Screen, search: &str) {
    screen.press(Key::N);
    screen.type_text(search);
    screen.press(Key::Enter);
    screen.press(Key::Enter);
}

#[test]
fn six_buttons_of_six_kinds_are_made_changed_sorted_and_one_deleted_with_the_keyboard() {
    let mut screen = Screen::with(&[]);
    make(&mut screen, "mute my mic");
    make(&mut screen, "youtube.com");
    make(&mut screen, "calculator");
    make(&mut screen, "lock it");
    make(&mut screen, "play and pause");
    // A script: N, its name in the search, the text in the editor, "Use this script", a name, Add.
    screen.press(Key::N);
    screen.type_text("run a script");
    screen.press(Key::Enter);
    screen.type_text("echo hello");
    screen.tab_to_within("way-script-use", 6);
    screen.press(Key::Enter);
    screen.type_text("Hello");
    screen.press(Key::Enter);
    screen.settle();
    let script = screen.ids().last().cloned().expect("the script is made");
    assert_eq!(
        screen.ids(),
        [
            "mic",
            "youtube",
            "calculator",
            "lock",
            "play-and-pause",
            script.as_str()
        ],
        "six made, in the order they were added: {:?}",
        screen.shown()
    );

    // Home takes the first button; three arrows to the right reach the lock, the fourth of the first row.
    screen.press(Key::Home);
    for _ in 0..3 {
        screen.press(Key::ArrowRight);
    }
    assert_eq!(screen.chosen(), Some("lock"), "the lock is chosen");

    // Enter lands in the name field; Change is the control before it, one Shift + Tab back.
    screen.press(Key::Enter);
    screen.shift(Key::Tab);
    assert_eq!(
        screen.ctx.memory(|m| m.focused()),
        Some(super::super::screen_tests::id("buttons-edit-change")),
        "Change has the keyboard"
    );
    screen.press(Key::Enter);
    screen.settle();
    assert!(
        screen.find("What should your PC do?").is_some(),
        "{:?}",
        screen.shown()
    );
    // The first arrow takes the first card, the second the card that puts it to sleep.
    screen.press(Key::ArrowDown);
    screen.press(Key::ArrowDown);
    screen.press(Key::Enter);
    screen.settle();
    assert!(
        file(&screen).contains("sleep"),
        "the lock is changed to sleep: {}",
        file(&screen)
    );
    assert_eq!(screen.ids().len(), 6, "changing keeps every button");
    assert_eq!(screen.ids()[3], "lock", "and the lock keeps its place");

    // Sorted with Shift and an arrow: the first button goes after the second.
    screen.press(Key::Home);
    screen.shift(Key::ArrowRight);
    assert_eq!(
        screen.read_order(),
        [
            "youtube",
            "mic",
            "calculator",
            "lock",
            "play-and-pause",
            script.as_str()
        ],
        "sorted"
    );

    // The calculator, next to the first button now, is deleted with the Delete key.
    screen.press(Key::ArrowRight);
    assert_eq!(screen.chosen(), Some("calculator"));
    screen.press(Key::Delete);
    screen.settle();
    assert_eq!(
        screen.read_order(),
        ["youtube", "mic", "lock", "play-and-pause", script.as_str()],
        "one deleted"
    );
}
