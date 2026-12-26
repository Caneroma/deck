//! Every shortcut of the PC window and every gesture of the phone and the tablet,
//! in one table each. The sheet (`shortcuts_sheet.rs`) only draws them. Each key
//! of "On this PC" names the code that takes it (`By`), and a test feeds every one
//! of them to that code: a line whose key nobody takes fails the test.

use eframe::egui::{Context, Key, KeyboardShortcut, Modifiers};

#[cfg(test)]
use crate::buttons::controls::{self, KeyRoute};
use crate::buttons::keys::Spot;
#[cfg(test)]
use crate::buttons::keys::{self, Act, Board};
#[cfg(test)]
use crate::buttons::places::Cells;
#[cfg(test)]
use crate::buttons::way::{nav, sheet};
#[cfg(test)]
use crate::sections;
#[cfg(test)]
use eframe::egui::{Event, RawInput};

/// Which code takes a key. The test calls that code with the key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// `sections::take_shortcut`: Ctrl with 1 to 4.
    Section,
    /// `take_quit`: Ctrl with Q.
    Quit,
    /// `take_opener`: ? and F1.
    Opener,
    /// `keys::decide` with the keyboard at this spot of Your Decks.
    Deck(Spot),
    /// `controls::slider_key`.
    Slider,
    /// `controls::few_key_choice`: one of a few.
    Few,
    /// `controls::key_route`: a control without the keys takes Enter.
    Take,
    /// `controls::key_route`: a control with the keys gives them back on Esc.
    Give,
    /// The sheet of a way: `nav::plain_key` for Esc, `sheet::steer_tab` for Tab.
    Way,
    /// egui takes it (its buttons and its focus). No code of ours; not fed here.
    Egui(&'static str),
    /// Not fed to a function here; the reason.
    Untested(&'static str),
}

/// One piece of a line, from the left: modifier keys (each is one way of the
/// chord: "Shift or Alt"), a key, a joining word, a dash, or a word that is not a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Mods(&'static [Modifiers]),
    Key(Key, By),
    Or,
    Dash,
    Word(&'static str, By),
}

/// A line of the table: its words and the keys at its right.
#[derive(Clone, Copy, Debug)]
pub struct Line {
    pub words: &'static str,
    pub parts: &'static [Part],
}

/// A group under a small heading.
#[derive(Clone, Copy, Debug)]
pub struct Group {
    pub name: &'static str,
    pub lines: &'static [Line],
}

/// What a cap shows: a word, a picture (the arrows), or a joining word or dash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    Word(&'static str),
    Icon(&'static str),
    Or,
    Dash,
}

#[cfg(test)]
const NONE: &[Modifiers] = &[Modifiers::NONE];
const CTRL: &[Modifiers] = &[Modifiers::COMMAND];
const SHIFT: &[Modifiers] = &[Modifiers::SHIFT];
const SHIFT_OR_ALT: &[Modifiers] = &[Modifiers::SHIFT, Modifiers::ALT];

const ARROWS: [Key; 4] = [
    Key::ArrowLeft,
    Key::ArrowUp,
    Key::ArrowDown,
    Key::ArrowRight,
];

/// The tile the deck tests look at: a button, the first of the row, with the keys
/// of a deck of three where the second is open.
const CELL: Spot = Spot::Cell(0);

/// The lines "On this PC", left column then right column.
pub const LEFT: [Group; 2] = [
    Group {
        name: "Everywhere",
        lines: &[
            Line {
                words: "Go to Your Decks, Devices, Pages, Settings",
                parts: &[
                    Part::Mods(CTRL),
                    Part::Key(Key::Num1, By::Section),
                    Part::Dash,
                    Part::Key(Key::Num4, By::Section),
                ],
            },
            Line {
                words: "Move around",
                parts: &[
                    Part::Key(Key::ArrowLeft, By::Deck(CELL)),
                    Part::Key(Key::ArrowUp, By::Deck(CELL)),
                    Part::Key(Key::ArrowDown, By::Deck(CELL)),
                    Part::Key(Key::ArrowRight, By::Deck(CELL)),
                ],
            },
            Line {
                words: "Next control, or the one before",
                parts: &[
                    Part::Key(
                        Key::Tab,
                        By::Egui("egui moves the focus to the next control"),
                    ),
                    Part::Or,
                    Part::Mods(SHIFT),
                    Part::Key(Key::Tab, By::Egui("egui moves the focus back")),
                ],
            },
            Line {
                words: "Take or change",
                parts: &[
                    Part::Key(Key::Enter, By::Deck(CELL)),
                    Part::Or,
                    Part::Key(
                        Key::Space,
                        By::Egui("egui's buttons are pressed by Space when they have the focus"),
                    ),
                ],
            },
            Line {
                words: "Back, close",
                parts: &[Part::Key(Key::Escape, By::Deck(Spot::Column))],
            },
            Line {
                words: "This list",
                parts: &[
                    Part::Mods(SHIFT),
                    Part::Key(Key::Slash, By::Opener),
                    Part::Or,
                    Part::Key(Key::F1, By::Opener),
                ],
            },
            Line {
                words: "Quit",
                parts: &[Part::Mods(CTRL), Part::Key(Key::Q, By::Quit)],
            },
        ],
    },
    Group {
        name: "On a deck",
        lines: &[
            Line {
                words: "New button",
                parts: &[Part::Key(Key::N, By::Deck(CELL))],
            },
            Line {
                words: "Move it",
                parts: &[
                    Part::Mods(SHIFT_OR_ALT),
                    Part::Key(ARROWS[0], By::Deck(CELL)),
                    Part::Key(ARROWS[1], By::Deck(CELL)),
                    Part::Key(ARROWS[2], By::Deck(CELL)),
                    Part::Key(ARROWS[3], By::Deck(CELL)),
                ],
            },
            Line {
                words: "Delete it, with Undo",
                parts: &[Part::Key(Key::Delete, By::Deck(CELL))],
            },
            Line {
                words: "Deck before, next deck",
                parts: &[
                    Part::Key(Key::PageUp, By::Deck(CELL)),
                    Part::Key(Key::PageDown, By::Deck(CELL)),
                ],
            },
            Line {
                words: "First, last button",
                parts: &[
                    Part::Key(Key::Home, By::Deck(CELL)),
                    Part::Key(Key::End, By::Deck(CELL)),
                ],
            },
        ],
    },
];

pub const RIGHT: [Group; 2] = [
    Group {
        name: "On a wheel or a slider",
        lines: &[
            Line {
                words: "Take it",
                parts: &[Part::Key(Key::Enter, By::Take)],
            },
            Line {
                words: "A little",
                parts: &[
                    Part::Key(ARROWS[0], By::Slider),
                    Part::Key(ARROWS[1], By::Slider),
                    Part::Key(ARROWS[2], By::Slider),
                    Part::Key(ARROWS[3], By::Slider),
                ],
            },
            Line {
                words: "A lot, on a slider",
                parts: &[
                    Part::Key(Key::PageUp, By::Slider),
                    Part::Key(Key::PageDown, By::Slider),
                ],
            },
            Line {
                words: "All the way, on a slider",
                parts: &[
                    Part::Key(Key::Home, By::Slider),
                    Part::Key(Key::End, By::Slider),
                ],
            },
            Line {
                words: "One of a few: next or before",
                parts: &[
                    Part::Key(ARROWS[0], By::Few),
                    Part::Key(ARROWS[1], By::Few),
                    Part::Key(ARROWS[2], By::Few),
                    Part::Key(ARROWS[3], By::Few),
                ],
            },
            Line {
                words: "Let go",
                parts: &[Part::Key(Key::Escape, By::Give)],
            },
        ],
    },
    Group {
        name: "While you make a button",
        lines: &[
            Line {
                words: "Just type to search",
                parts: &[Part::Word(
                    "A–Z",
                    By::Untested(
                        "typing goes into the search field the way's page draws; the field has no key of its own",
                    ),
                )],
            },
            Line {
                words: "Take the first",
                parts: &[Part::Key(
                    Key::Enter,
                    By::Untested(
                        "Enter in the search field is read inside the way's page drawing (sheet::steer)",
                    ),
                )],
            },
            Line {
                words: "Next field, or the one before",
                parts: &[
                    Part::Key(Key::Tab, By::Way),
                    Part::Or,
                    Part::Mods(SHIFT),
                    Part::Key(Key::Tab, By::Way),
                ],
            },
            Line {
                words: "One step back",
                parts: &[Part::Key(Key::Escape, By::Way)],
            },
        ],
    },
];

/// The gestures of the phone and the tablet, in the order the phone's sheet shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drawing {
    Swipe,
    Hold,
    Wheel,
    List,
    Slide,
    Tap,
    TwoTap,
    Scroll,
    Three,
    Wake,
    /// A picture of the picture font.
    Icon(&'static str),
}

#[derive(Clone, Copy, Debug)]
pub struct Gesture {
    pub drawing: Drawing,
    pub words: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct GestureGroup {
    pub name: &'static str,
    pub gestures: &'static [Gesture],
}

/// The gestures, in two columns: the first three groups at the left, the others at
/// the right (the tablet's split; the phone shows them as one list).
pub const GESTURES_LEFT: [GestureGroup; 3] = [
    GestureGroup {
        name: "Deck",
        gestures: &[
            Gesture {
                drawing: Drawing::Swipe,
                words: "Swipe sideways: next deck",
            },
            Gesture {
                drawing: Drawing::Hold,
                words: "Hold a running script: it stops",
            },
            Gesture {
                drawing: Drawing::Wheel,
                words: "Slide on a wheel or a slider: change it",
            },
            Gesture {
                drawing: Drawing::List,
                words: "A tile with an arrow: opens a list",
            },
        ],
    },
    GestureGroup {
        name: "Keyboard",
        gestures: &[
            Gesture {
                drawing: Drawing::Icon("keyboard"),
                words: "Type, then Send: the text goes to the PC",
            },
            Gesture {
                drawing: Drawing::Icon("keyboard"),
                words: "The keys and shortcuts under it: one tap each",
            },
        ],
    },
    GestureGroup {
        name: "Calm clock",
        gestures: &[Gesture {
            drawing: Drawing::Wake,
            words: "The first touch only wakes the screen",
        }],
    },
];

pub const GESTURES_RIGHT: [GestureGroup; 2] = [
    GestureGroup {
        name: "Touchpad",
        gestures: &[
            Gesture {
                drawing: Drawing::Slide,
                words: "Slide: move the pointer",
            },
            Gesture {
                drawing: Drawing::Tap,
                words: "Tap: click",
            },
            Gesture {
                drawing: Drawing::TwoTap,
                words: "Two-finger tap: right click",
            },
            Gesture {
                drawing: Drawing::Scroll,
                words: "Two fingers: scroll",
            },
            Gesture {
                drawing: Drawing::Three,
                words: "Three fingers up, down, left, right or tap",
            },
        ],
    },
    GestureGroup {
        name: "Numpad",
        gestures: &[Gesture {
            drawing: Drawing::Icon("arrow-clockwise"),
            words: "Hold a key: it repeats",
        }],
    },
];

/// The words of a key, as its cap shows them.
fn key_cap(key: Key) -> Cap {
    match key {
        Key::ArrowLeft => Cap::Icon("arrow-left"),
        Key::ArrowRight => Cap::Icon("arrow-right"),
        Key::ArrowUp => Cap::Icon("arrow-up"),
        Key::ArrowDown => Cap::Icon("arrow-down"),
        Key::Num1 => Cap::Word("1"),
        Key::Num4 => Cap::Word("4"),
        Key::Q => Cap::Word("Q"),
        Key::N => Cap::Word("N"),
        Key::F1 => Cap::Word("F1"),
        Key::Escape => Cap::Word("Esc"),
        Key::Enter => Cap::Word("Enter"),
        Key::Space => Cap::Word("Space"),
        Key::Tab => Cap::Word("Tab"),
        Key::Delete => Cap::Word("Delete"),
        Key::Home => Cap::Word("Home"),
        Key::End => Cap::Word("End"),
        Key::PageUp => Cap::Word("Page up"),
        Key::PageDown => Cap::Word("Page down"),
        // Shift with the slash key is the question mark; see `caps`.
        Key::Slash => Cap::Word("/"),
        _ => Cap::Word("key"),
    }
}

/// The word of a modifier key.
fn mods_cap(modifiers: Modifiers) -> Cap {
    if modifiers.command || modifiers.ctrl {
        Cap::Word("Ctrl")
    } else if modifiers.shift {
        Cap::Word("Shift")
    } else {
        Cap::Word("Alt")
    }
}

/// The caps of a line, from the left. A modifier group shows its words once, before
/// the first key that it is held for; Shift with the slash key is one "?" cap.
pub fn caps(parts: &[Part]) -> Vec<Cap> {
    let mut out = Vec::new();
    let mut active: Option<&[Modifiers]> = None;
    let mut shown = false;
    for part in parts {
        match *part {
            Part::Mods(alternatives) => {
                active = Some(alternatives);
                shown = false;
            }
            Part::Or => {
                out.push(Cap::Or);
                active = None;
            }
            Part::Dash => out.push(Cap::Dash),
            Part::Word(word, _) => out.push(Cap::Word(word)),
            Part::Key(key, _) => {
                if let Some(alternatives) = active {
                    if alternatives == SHIFT && key == Key::Slash {
                        out.push(Cap::Word("?"));
                        shown = true;
                        continue;
                    }
                    if !shown {
                        for (index, modifiers) in alternatives.iter().enumerate() {
                            if index > 0 {
                                out.push(Cap::Or);
                            }
                            out.push(mods_cap(*modifiers));
                        }
                        shown = true;
                    }
                }
                out.push(key_cap(key));
            }
        }
    }
    out
}

/// Every key of a line with the modifiers it is taken with and the code that takes it.
#[cfg(test)]
pub fn checks(parts: &[Part]) -> Vec<(Modifiers, Key, By)> {
    let mut out = Vec::new();
    let mut active: Option<&[Modifiers]> = None;
    for part in parts {
        match *part {
            Part::Mods(alternatives) => active = Some(alternatives),
            Part::Or => active = None,
            Part::Key(key, by) => {
                for modifiers in active.unwrap_or(NONE) {
                    out.push((*modifiers, key, by));
                }
            }
            Part::Dash | Part::Word(..) => {}
        }
    }
    out
}

/// Ctrl+Q. Quitting itself, and the question before it, are the window's.
pub fn take_quit(ctx: &Context) -> bool {
    let quit = KeyboardShortcut::new(Modifiers::COMMAND, Key::Q);
    ctx.input_mut(|input| input.consume_shortcut(&quit))
}

/// ? or F1 opens the list, unless `blocked`: somebody types in a field, records keys,
/// or another sheet or question is open. Blocked, the keys are left alone.
pub fn take_opener(ctx: &Context, blocked: bool) -> bool {
    if blocked {
        return false;
    }
    ctx.input_mut(|input| {
        input.consume_key(Modifiers::SHIFT, Key::Slash)
            || input.consume_key(Modifiers::NONE, Key::F1)
    })
}

/// What the table's code does with one key pressed with `modifiers`, on a fresh
/// frame: `Some(true)` when it is taken. `None` for the lines that egui or a
/// function of the page takes, which the test names instead of feeding.
#[cfg(test)]
fn taken(by: By, modifiers: Modifiers, key: Key) -> Option<bool> {
    let ctx = press(modifiers, key);
    let plain = modifiers.is_none();
    let board = Board {
        decks: 3,
        open: 1,
        buttons: 5,
        ..Board::default()
    };
    let cells = cells();
    let result = match by {
        By::Section => sections::take_shortcut(&ctx).is_some(),
        By::Quit => take_quit(&ctx),
        By::Opener => take_opener(&ctx, false),
        By::Deck(spot) => keys::decide(spot, key, modifiers, &board, &cells) != Act::Nothing,
        By::Slider => controls::slider_key(key).is_some(),
        By::Few => controls::few_key_choice(None, 3, key).is_some(),
        By::Take => controls::key_route(false, false, key, plain) == KeyRoute::Take,
        By::Give => controls::key_route(false, true, key, plain) == KeyRoute::Give,
        By::Way => {
            if modifiers.shift {
                sheet::steer_tab(&ctx, &[], None);
                !has_key(&ctx, key)
            } else {
                nav::plain_key(&ctx, key)
            }
        }
        By::Egui(_) | By::Untested(_) => return None,
    };
    Some(result)
}

/// A fresh frame with one key pressed, with its modifiers.
#[cfg(test)]
fn press(modifiers: Modifiers, key: Key) -> Context {
    let ctx = Context::default();
    ctx.begin_pass(RawInput {
        events: vec![Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers,
        }],
        ..RawInput::default()
    });
    ctx
}

/// Whether the press of `key` is still in the frame (nothing took it).
#[cfg(test)]
fn has_key(ctx: &Context, key: Key) -> bool {
    ctx.input(|input| {
        input
            .events
            .iter()
            .any(|event| matches!(event, Event::Key { key: pressed, pressed: true, .. } if *pressed == key))
    })
}

/// The cells of three decks' open one: five buttons in a row, the Add place after them.
#[cfg(test)]
fn cells() -> Cells {
    use deck_host::macros::places::Place;
    use deck_host::macros::tiles::{Size, Tile};
    let tiles = [0, 1, 2, 3, 4].map(|i| Tile {
        size: Size::new(1, 1),
        stored: Some(Place::new(0, i)),
    });
    Cells::of(&tiles)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_lines() -> impl Iterator<Item = &'static Line> {
        LEFT.iter()
            .chain(RIGHT.iter())
            .flat_map(|group| group.lines.iter())
    }

    /// Walks the table: every key of "On this PC" is taken by the code it names. The
    /// lines that egui or a page's drawing takes are named with their reason and not fed.
    #[test]
    fn every_key_on_this_pc_is_taken_by_the_code_that_takes_it() {
        let mut named = Vec::new();
        for line in all_lines() {
            for part in line.parts {
                if let Part::Key(_, by) | Part::Word(_, by) = part
                    && let By::Egui(reason) | By::Untested(reason) = by
                {
                    assert!(!reason.is_empty(), "{}: no reason", line.words);
                    if named.last() != Some(&line.words) {
                        named.push(line.words);
                    }
                }
            }
            for (modifiers, key, by) in checks(line.parts) {
                match taken(by, modifiers, key) {
                    Some(true) => {}
                    Some(false) => panic!(
                        "{}: {modifiers:?} {key:?} is taken by nobody ({by:?})",
                        line.words
                    ),
                    None => {}
                }
            }
        }
        // The named ones: egui's Tab, Space and the Tab of the way's focus are not fed.
        assert_eq!(
            named,
            [
                "Next control, or the one before",
                "Take or change",
                "Just type to search",
                "Take the first",
            ],
            "the lines that are named instead of fed"
        );
    }

    /// Every line keeps a cap for each of its keys, so nothing is shown without a check.
    #[test]
    fn every_line_has_as_many_keys_as_checks() {
        for line in all_lines() {
            let keys = line
                .parts
                .iter()
                .filter(|part| matches!(part, Part::Key(..)))
                .count();
            let alternatives = checks(line.parts).len();
            assert!(alternatives >= keys, "{}", line.words);
        }
    }

    /// ? and F1 open the list; with a field typed in, another sheet open or keys
    /// recorded they do nothing and are left in the frame.
    #[test]
    fn question_mark_and_f1_open_the_list_unless_somebody_types() {
        let question = press(Modifiers::SHIFT, Key::Slash);
        assert!(take_opener(&question, false), "? opens the list");
        assert!(!has_key(&question, Key::Slash), "? is taken");

        let f1 = press(Modifiers::NONE, Key::F1);
        assert!(take_opener(&f1, false), "F1 opens the list");

        for blocked_key in [(Modifiers::SHIFT, Key::Slash), (Modifiers::NONE, Key::F1)] {
            let ctx = press(blocked_key.0, blocked_key.1);
            assert!(
                !take_opener(&ctx, true),
                "{blocked_key:?} waits while blocked"
            );
            assert!(
                has_key(&ctx, blocked_key.1),
                "{blocked_key:?} is left alone"
            );
        }
    }

    /// The caps of a line come from its keys: Shift with the slash is a "?", a
    /// modifier shows once for its run of keys, and "Shift or Alt" joins two ways.
    #[test]
    fn the_caps_come_from_the_keys() {
        let quit = LEFT[0].lines[6];
        assert_eq!(caps(quit.parts), [Cap::Word("Ctrl"), Cap::Word("Q")]);

        let range = LEFT[0].lines[0];
        assert_eq!(
            caps(range.parts),
            [Cap::Word("Ctrl"), Cap::Word("1"), Cap::Dash, Cap::Word("4")]
        );

        let list = LEFT[0].lines[5];
        assert_eq!(caps(list.parts), [Cap::Word("?"), Cap::Or, Cap::Word("F1")]);

        let move_it = LEFT[1].lines[1];
        let shown = caps(move_it.parts);
        assert_eq!(
            &shown[..3],
            [Cap::Word("Shift"), Cap::Or, Cap::Word("Alt")],
            "the modifiers are shown once"
        );
        assert_eq!(shown.len(), 3 + 4);
    }

    /// Each gesture is named once, and the phone's list has the words of the table.
    #[test]
    fn each_gesture_of_the_devices_is_named_once() {
        let words: Vec<&str> = GESTURES_LEFT
            .iter()
            .chain(GESTURES_RIGHT.iter())
            .flat_map(|group| group.gestures.iter().map(|gesture| gesture.words))
            .collect();
        let mut unique = words.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), words.len(), "a gesture is named twice");
        assert!(words.contains(&"Two-finger tap: right click"));
        assert_eq!(words.len(), 13, "the gestures of the paper: 13 lines");
        assert!(words.contains(&"Hold a key: it repeats"));
    }
}
