//! What a button can do, as a person chooses it: the table of choices with the
//! words they are found by, which choice a stored button is, and the name,
//! picture and colour a choice fills in. What the person has set themselves
//! stays when the choice changes. No drawing here.
//!
//! A later way to use a choice (held down, a wheel, a slider) is a property of
//! the choice, so it belongs in this table.

use std::path::Path;

use deck_host::macros::registry::MacroKind;
use deck_host::programs::{OPENER, Program, order_key};

use crate::macros::address;
use crate::macros::colour::SWATCHES;
use crate::macros::command_line::{join_line, split_line};
use crate::macros::model::{MAX_LABEL_CHARS, MacroForm};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Choice {
    #[default]
    Program,
    Website,
    Folder,
    Screenshot,
    Lock,
    Sleep,
    Mic,
    Sound,
    PlayPause,
    Next,
    Previous,
    Volume,
    Keys,
    Script,
    /// A level button (a wheel or a slider). Not one of the choices a person picks
    /// yet: only a button that is already one is shown as one.
    Level,
    /// A button that chooses one of a few outputs. Not picked yet either: only a
    /// button that is already one is shown as one.
    Few,
    /// The Music tile. Not picked yet either: only a button that is already one is shown as one.
    Music,
    /// The AI limits tile. Not picked yet either: only a button that is already one is shown as one.
    Limits,
    /// The timer tile (1 by 1): it sets a timer that rings on this PC. Picked from "Control this PC".
    Timer,
}

/// One choice.
pub struct Info {
    pub choice: Choice,
    /// The name a button of this choice gets.
    pub button: &'static str,
    pub picture: &'static str,
    pub colour: &'static str,
}

const AMBER: &str = SWATCHES[1];
const GREEN: &str = SWATCHES[2];
const CYAN: &str = SWATCHES[3];
const BLUE: &str = SWATCHES[4];
const VIOLET: &str = SWATCHES[5];
const SLATE: &str = SWATCHES[6];

/// The choices, in the order they stand in.
pub const CHOICES: [Info; 15] = [
    Info {
        choice: Choice::Program,
        button: "Program",
        picture: "app-window",
        colour: CYAN,
    },
    Info {
        choice: Choice::Website,
        button: "Website",
        picture: "globe",
        colour: BLUE,
    },
    Info {
        choice: Choice::Folder,
        button: "Folder",
        picture: "folder",
        colour: AMBER,
    },
    Info {
        choice: Choice::Screenshot,
        button: "Screenshot",
        picture: "image",
        colour: SLATE,
    },
    Info {
        choice: Choice::Lock,
        button: "Lock",
        picture: "lock-simple",
        colour: SLATE,
    },
    Info {
        choice: Choice::Sleep,
        button: "Sleep",
        picture: "moon",
        colour: VIOLET,
    },
    Info {
        choice: Choice::Mic,
        button: "Mic",
        picture: "microphone",
        colour: GREEN,
    },
    Info {
        choice: Choice::Sound,
        button: "Sound",
        picture: "speaker-high",
        colour: CYAN,
    },
    Info {
        choice: Choice::PlayPause,
        button: "Play and pause",
        picture: "play",
        colour: CYAN,
    },
    Info {
        choice: Choice::Next,
        button: "Next song",
        picture: "skip-forward",
        colour: CYAN,
    },
    Info {
        choice: Choice::Previous,
        button: "Previous song",
        picture: "skip-back",
        colour: CYAN,
    },
    Info {
        choice: Choice::Volume,
        button: "Louder",
        picture: "speaker-high",
        colour: CYAN,
    },
    Info {
        choice: Choice::Keys,
        button: "Keys",
        picture: "keyboard",
        colour: BLUE,
    },
    Info {
        choice: Choice::Script,
        button: "Script",
        picture: "file-code",
        colour: SLATE,
    },
    Info {
        choice: Choice::Level,
        button: "Volume",
        picture: "speaker-high",
        colour: CYAN,
    },
];

/// The looks of the two tiles that only show. Not in `CHOICES`: a person does not pick them yet.
const MUSIC_INFO: Info = Info {
    choice: Choice::Music,
    button: "Music player",
    picture: "music-notes",
    colour: CYAN,
};

const LIMITS_INFO: Info = Info {
    choice: Choice::Limits,
    button: "AI limits",
    picture: "gauge",
    colour: VIOLET,
};

/// The look a button of one of a few starts with. It is not one of `CHOICES`: a person
/// does not pick "one of a few" as a kind of button, they pick the outputs on its page.
/// The look of the timer tile. Not in `CHOICES`: it is picked on "Control this PC", not in the first answers.
const TIMER_INFO: Info = Info {
    choice: Choice::Timer,
    button: "Timer",
    picture: "timer",
    colour: VIOLET,
};

const FEW_INFO: Info = Info {
    choice: Choice::Few,
    button: "Sound goes to",
    picture: "headphones",
    colour: BLUE,
};

pub fn info(choice: Choice) -> &'static Info {
    match choice {
        Choice::Few => return &FEW_INFO,
        Choice::Music => return &MUSIC_INFO,
        Choice::Limits => return &LIMITS_INFO,
        Choice::Timer => return &TIMER_INFO,
        _ => {}
    }
    CHOICES
        .iter()
        .find(|info| info.choice == choice)
        .expect("every choice that is made is in the table")
}

/// The name, picture and colour the app fills in for a button as it is set up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filled {
    pub name: String,
    pub picture: &'static str,
    pub colour: &'static str,
}

/// The choice a button's fields are: what it does. Whether it shows on and off
/// is an option of the button (its switch), never a choice of its own.
pub fn of_form(form: &MacroForm) -> Choice {
    match form.kind {
        MacroKind::Url => Choice::Website,
        MacroKind::Mic => Choice::Mic,
        MacroKind::Sound => Choice::Sound,
        MacroKind::Lock => Choice::Lock,
        MacroKind::Sleep => Choice::Sleep,
        // Only "Press keys" holds or shows on and off, whatever key it is.
        MacroKind::Hotkey if form.hold || form.switch.is_some() => Choice::Keys,
        MacroKind::Script => Choice::Script,
        MacroKind::Level => Choice::Level,
        MacroKind::Few => Choice::Few,
        MacroKind::Music => Choice::Music,
        MacroKind::Limits => Choice::Limits,
        MacroKind::Timer => Choice::Timer,
        MacroKind::Hotkey => of_chord(&form.chord),
        MacroKind::Command if form.switch.is_none() && folder_path(form).is_some() => {
            Choice::Folder
        }
        MacroKind::Command => Choice::Program,
    }
}

/// The choice whose keys `chord` are: "Press keys" unless it is one key that
/// has a choice of its own.
fn of_chord(chord: &[String]) -> Choice {
    let [key] = chord else {
        return Choice::Keys;
    };
    match key.as_str() {
        "print_screen" => Choice::Screenshot,
        "play_pause" => Choice::PlayPause,
        "next_track" => Choice::Next,
        "prev_track" => Choice::Previous,
        "volume_up" | "volume_down" => Choice::Volume,
        _ => Choice::Keys,
    }
}

/// How well `query` fits something called `name` that is also found by
/// `words`: the smaller the better, None when a word of the query is in neither.
/// Capitals and accents do not count.
pub fn fit(query: &str, name: &str, words: &str) -> Option<u8> {
    // Nothing asked for: everything fits, and no text has to be looked through.
    if query.trim().is_empty() {
        return Some(0);
    }
    let (query, name, words) = (order_key(query), order_key(name), order_key(words));
    let asked: Vec<&str> = query.split_whitespace().collect();
    if !asked
        .iter()
        .all(|word| name.contains(word) || words.contains(word))
    {
        return None;
    }
    let Some(first) = asked.first() else {
        return Some(0);
    };
    let starts_a_word = |text: &str| {
        text.split(|c: char| !c.is_alphanumeric())
            .any(|word| word.starts_with(first))
    };
    Some(if name.starts_with(query.trim()) {
        0
    } else if starts_a_word(&name) {
        1
    } else if name.contains(first) {
        2
    } else if starts_a_word(&words) {
        3
    } else {
        4
    })
}

/// A name as a button carries it: at most `MAX_LABEL_CHARS` characters.
pub fn label_of(name: &str) -> String {
    let cut: String = name.chars().take(MAX_LABEL_CHARS).collect();
    cut.trim().to_string()
}

/// The name a website button of `url` gets from the app: what its address is
/// called, else "Website".
pub fn website_name_of(url: &str) -> String {
    match address::website_name(url) {
        Some(name) => label_of(&name),
        None => info(Choice::Website).button.to_string(),
    }
}

/// Whether the name of a website button is one the app gives it (the default, or
/// what its address is called), so that it follows the address.
pub fn named_by_app(form: &MacroForm) -> bool {
    form.label == info(Choice::Website).button || form.label == website_name_of(&form.url)
}

/// The path a "Folder or file" button opens.
pub fn folder_path(form: &MacroForm) -> Option<String> {
    if form.kind != MacroKind::Command {
        return None;
    }
    let mut words = split_line(&form.program).ok()?;
    // A start menu shortcut is a program, though the same opener starts it.
    let shortcut = |path: &str| cfg!(windows) && path.to_ascii_lowercase().ends_with(".lnk");
    let opens = words.len() == 2
        && words[0] == OPENER
        && Path::new(&words[1]).is_absolute()
        && !shortcut(&words[1]);
    opens.then(|| words.remove(1))
}

/// The picture of our own that fits a program, from the groups it names.
pub fn picture_of(program: &Program) -> &'static str {
    // The first that fits counts: a video player is also an audio one, say.
    const KINDS: [(&str, &str); 22] = [
        ("WebBrowser", "globe"),
        ("Email", "envelope-simple"),
        ("TerminalEmulator", "terminal-window"),
        ("FileManager", "folder"),
        ("Calculator", "calculator"),
        ("InstantMessaging", "chat-circle-dots"),
        ("Chat", "chat-circle-dots"),
        ("IRCClient", "chat-circle-dots"),
        ("VideoConference", "video-camera"),
        ("Telephony", "video-camera"),
        ("Recorder", "record"),
        ("Game", "game-controller"),
        ("Video", "play"),
        ("Music", "music-notes"),
        ("Audio", "music-notes"),
        ("IDE", "code"),
        ("Development", "code"),
        ("TextEditor", "note-pencil"),
        ("WordProcessor", "note-pencil"),
        ("Graphics", "image"),
        ("Photography", "image"),
        ("Office", "article"),
    ];
    KINDS
        .iter()
        .find(|(kind, _)| program.categories.iter().any(|c| c == kind))
        .map_or(info(Choice::Program).picture, |(_, picture)| picture)
}

/// What the app fills in for `choice` with the fields of `form`; `program` is the
/// program of the list the form starts, if one of them.
pub fn filled(choice: Choice, form: &MacroForm, program: Option<&Program>) -> Filled {
    let info = info(choice);
    let mut name = info.button.to_string();
    let mut picture = info.picture;
    match choice {
        Choice::Program => {
            if let Some(program) = program {
                name = label_of(&program.name);
                picture = picture_of(program);
            }
        }
        Choice::Folder => {
            if let Some(path) = folder_path(form) {
                let path = Path::new(&path);
                if let Some(own) = path.file_name() {
                    name = label_of(&deck_host::programs::clean_name(&own.to_string_lossy()));
                }
                if path.is_file() {
                    picture = "article";
                }
            }
        }
        Choice::Volume if form.chord == ["volume_down"] => {
            name = "Quieter".to_string();
            picture = "speaker-low";
        }
        _ => {}
    }
    Filled {
        name,
        picture,
        colour: info.colour,
    }
}

/// The names and the picture a new button had before it was set up.
pub const NOT_SET_UP: [&str; 3] = ["", "New button", "Button"];
const NOT_SET_UP_PICTURE: &str = ":star";

/// Gives the form the name, picture and colour of `to`, except those the person
/// has set: whatever differs from `from`, which the app filled in before.
pub fn refill(form: &mut MacroForm, from: &Filled, to: &Filled) {
    let not_set_up = form.icon == NOT_SET_UP_PICTURE;
    if form.label == from.name || NOT_SET_UP.contains(&form.label.trim()) {
        form.label.clone_from(&to.name);
    }
    if form.colour.eq_ignore_ascii_case(from.colour) || not_set_up && form.colour == SLATE {
        form.colour = to.colour.to_string();
    }
    if not_set_up || form.icon.is_empty() || form.icon == format!(":{}", from.picture) {
        form.icon = format!(":{}", to.picture);
        form.site_icon = None;
    }
}

/// Forgets the program a command form starts, with its folder and environment.
fn clear_command(form: &mut MacroForm) {
    form.program.clear();
    form.cwd = None;
    form.env.clear();
}

/// Makes the form a button of choice `to`.
pub fn change(form: &mut MacroForm, from: &Filled, to: Choice) {
    let was = of_form(form);
    let key = |name: &str| vec![name.to_string()];
    form.kind = match to {
        Choice::Program | Choice::Folder => MacroKind::Command,
        Choice::Website => MacroKind::Url,
        Choice::Script => MacroKind::Script,
        Choice::Mic => MacroKind::Mic,
        Choice::Sound => MacroKind::Sound,
        Choice::Lock => MacroKind::Lock,
        Choice::Sleep => MacroKind::Sleep,
        Choice::Level => MacroKind::Level,
        Choice::Few => MacroKind::Few,
        Choice::Music => MacroKind::Music,
        Choice::Limits => MacroKind::Limits,
        Choice::Timer => MacroKind::Timer,
        _ => MacroKind::Hotkey,
    };
    // Another thing to do: the device and the words went with the old one.
    if was != to {
        form.device = None;
        form.switch = None;
        form.hold = false;
    }
    // Sleep asks first when it is chosen; lock never does.
    match to {
        Choice::Sleep if was != to => form.confirm = true,
        Choice::Lock if was != to => form.confirm = false,
        _ => {}
    }
    match to {
        Choice::Program | Choice::Folder if was != to => clear_command(form),
        Choice::Screenshot => form.chord = key("print_screen"),
        Choice::PlayPause => form.chord = key("play_pause"),
        Choice::Next => form.chord = key("next_track"),
        Choice::Previous => form.chord = key("prev_track"),
        Choice::Volume if form.chord != ["volume_down"] => form.chord = key("volume_up"),
        Choice::Keys if of_chord(&form.chord) != Choice::Keys => form.chord.clear(),
        _ => {}
    }
    let now = filled(to, form, None);
    refill(form, from, &now);
}

/// Makes the form start `program`.
pub fn take_program(form: &mut MacroForm, from: &Filled, program: &Program) {
    // A program that shows on and off keeps its way to know it.
    if of_form(form) != Choice::Program {
        form.device = None;
        form.switch = None;
    }
    form.kind = MacroKind::Command;
    clear_command(form);
    form.program = join_line(&program.command, &program.args);
    form.cwd.clone_from(&program.cwd);
    let now = filled(Choice::Program, form, Some(program));
    refill(form, from, &now);
}

/// Makes the form open the folder or file at `path`.
pub fn set_path(form: &mut MacroForm, from: &Filled, path: &str) {
    form.kind = MacroKind::Command;
    clear_command(form);
    form.program = join_line(OPENER, &[path.to_string()]);
    let now = filled(Choice::Folder, form, None);
    refill(form, from, &now);
}

/// Louder, or quieter.
pub fn set_louder(form: &mut MacroForm, from: &Filled, louder: bool) {
    let key = if louder { "volume_up" } else { "volume_down" };
    form.kind = MacroKind::Hotkey;
    form.chord = vec![key.to_string()];
    let now = filled(Choice::Volume, form, None);
    refill(form, from, &now);
}

/// The program of `programs` that `command` with `args` starts, and how many of
/// the arguments are its own: the ones after them are opened with it.
pub fn match_program(
    programs: &[Program],
    command: &str,
    args: &[String],
) -> Option<(usize, usize)> {
    let exact = programs
        .iter()
        .position(|p| p.command == command && p.args == args);
    if let Some(index) = exact {
        return Some((index, args.len()));
    }
    let longest = |a: &(usize, usize), b: &(usize, usize)| b.1.cmp(&a.1).then(a.0.cmp(&b.0));
    let with_more = programs
        .iter()
        .enumerate()
        .filter(|(_, p)| p.command == command && args.starts_with(&p.args))
        .map(|(index, p)| (index, p.args.len()))
        .min_by(longest);
    if with_more.is_some() {
        return with_more;
    }
    // The same program file written with and without its folder. What only runs
    // other things, told by its arguments, is not matched this way.
    let file = |path: &str| path.rsplit(['/', '\\']).next().unwrap_or(path).to_string();
    let bare = |path: &str| !path.contains(['/', '\\']);
    programs
        .iter()
        .position(|p| {
            p.args.is_empty()
                && (bare(&p.command) || bare(command))
                && file(&p.command) == file(command)
        })
        .map(|index| (index, 0))
}

/// Whether `text` is read as words, as options are, rather than as one thing.
fn read_as_words(text: &str) -> bool {
    text.starts_with(['-', '"', '\''])
}

/// What "Open this with it" shows for the arguments after a program's own.
pub fn shown_extra(extra: &[String]) -> String {
    let Some((first, rest)) = extra.split_first() else {
        return String::new();
    };
    if rest.is_empty() && !read_as_words(first) && first.trim() == first && !first.is_empty() {
        return first.clone();
    }
    let line = join_line(first, rest);
    if read_as_words(&line) {
        return line;
    }
    // The first word is put in quotes, so that the line is read as words again.
    let quoted = format!("\"{}\"", first.replace('"', "\"\""));
    match line.strip_prefix(first.as_str()) {
        Some(tail) => format!("{quoted}{tail}"),
        None => line,
    }
}

/// The arguments a text in "Open this with it" stands for.
pub fn typed_extra(text: &str) -> Result<Vec<String>, &'static str> {
    let text = text.trim();
    if text.is_empty() {
        Ok(Vec::new())
    } else if read_as_words(text) {
        split_line(text)
    } else {
        Ok(vec![text.to_string()])
    }
}

#[cfg(test)]
mod tests;
