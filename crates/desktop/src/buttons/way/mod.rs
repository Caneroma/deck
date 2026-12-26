//! "Making a button": the way of three steps. `sentence` says what a button
//! does, `find` says what typing finds, `results` makes what is found, and
//! `search` keeps a search between frames. This file is the state of the way:
//! the pages it has come through, the button it has made so far, and the
//! search. Nothing is stored here; a button is stored only when it is added.
//! The sheet that draws it is `sheet`, with one file for each page.

pub mod change;
pub mod choose;
pub mod few_pick;
pub mod find;
pub mod hero;
pub mod hero_control;
pub mod hero_few;
pub mod last;
pub mod level;
pub mod limit_pick;
pub mod look_parts;
pub mod made;
pub mod nav;
pub mod open;
pub mod options;
pub mod parts;
pub mod path;
pub mod pc;
pub mod picture_find;
pub mod pictures;
pub mod press;
pub mod program_pick;
pub mod reach;
pub mod recorder;
pub mod results;
pub mod script;
pub mod script_page;
pub mod search;
pub mod sentence;
pub mod sheet;
pub mod sound;
pub mod starters;
pub mod teach;
pub mod tips;
pub mod use_page;
pub mod watch;
pub mod what;
pub mod which;

pub use self::program_pick::{OneOf, Only};
use self::recorder::Recorder;
use self::search::Search;
use self::sheet::Find;
use self::watch::Teach;
use crate::buttons::choices::{Choice, Filled};
use crate::buttons::edit_model::Outcome;
use crate::buttons::overlay::Search as Field;
use crate::macros::colour::nearest_swatch;
use crate::macros::model::MacroForm;

/// A page of the way. What a page leads to from the search, and what its
/// sentence says while nothing is answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    /// "What should your button do?", before anything is chosen.
    What,
    /// "What should it open?": programs, websites and folders.
    Open,
    /// "Press the keys now": the keys, for a program the program that gets them,
    /// and what is asked for them next, when the search said it.
    Keys {
        only: Option<Only>,
        then: Option<Then>,
    },
    /// "What should it do?": the sound, the mic and the music keys.
    Sound,
    /// "In which program?": the program a made or stored button's keys or mic are for.
    ProgramOf(OneOf),
    /// "What should your PC do?": lock, sleep and the screenshot.
    Pc,
    /// The watch of "Show on and off": "Turn it on now", "Found it" and the rest.
    Teach,
    /// "What should it run?": a script the button runs.
    Script,
    /// "What should it run to turn it off?": "Another script turns it off".
    OffScript,
    /// "Write its path": the place of a file found by hand, when there is no file window.
    Path(Find),
    /// "This is your button": the made button, its name, picture, colour and options.
    Last,
    /// "Choose a picture": the whole library, from the last page.
    Pictures,
    /// "How do you want to use it?": a wheel, a slider or two buttons, for a level.
    Use(level::Pick),
    /// "And when you turn it left?": the keys for turning left of a wheel, after
    /// the keys for right.
    WheelLeft(Vec<String>),
    /// "Which program?": the program a volume of one program is for.
    VolumeOf,
    /// "Which one?": the provider whose AI limits the tile shows.
    Limits,
}

/// What the search asked for together with "Press keys".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    /// "Show on and off" is on.
    OnOff,
    /// "Use it as a wheel": the keys for turning left are asked next.
    Wheel,
}

/// The tabs of "What should it open?".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Programs,
    Websites,
    Folders,
}

/// A button as far as the way has made it: its choice and its form, the picture
/// the way gave it first (the picture row starts with it), and whether the person
/// has to name it. Nothing is stored with it; it is stored when it is added.
#[derive(Clone, Debug, PartialEq)]
pub struct Made {
    pub choice: Choice,
    pub form: MacroForm,
    pub base: String,
    pub nameless: bool,
    /// The name and colour the way gave it first: what differs, the person set.
    pub offered: (String, &'static str),
}

impl Made {
    /// The button of `choice` as the way makes it: its base picture, and whether it needs a name.
    pub fn new(choice: Choice, form: MacroForm) -> Self {
        let base = form
            .icon
            .strip_prefix(':')
            .unwrap_or(&form.icon)
            .to_string();
        let nameless = made::needs_name(choice, &form);
        Self {
            offered: (form.label.clone(), nearest_swatch(&form.colour)),
            choice,
            form,
            base,
            nameless,
        }
    }

    /// The button `taken` makes, keeping what the person set on this one: its
    /// name, picture and colour, and the options it still has.
    fn remade(&self, choice: Choice, taken: MacroForm) -> Self {
        let new = Self::new(choice, taken);
        let from = Filled {
            name: self.offered.0.clone(),
            picture: crate::macros::picture::picture_for(&format!(":{}", self.base), false),
            colour: self.offered.1,
        };
        let form = change::made_form(&self.form, &from, &new.form, choice);
        Self { form, ..new }
    }

    /// The button a stored one is, as the way holds it while it is changed.
    pub fn of_change(change: &change::Change) -> Self {
        Self {
            offered: (
                change.form.label.clone(),
                nearest_swatch(&change.form.colour),
            ),
            choice: change.choice,
            form: change.form.clone(),
            base: change
                .form
                .icon
                .strip_prefix(':')
                .unwrap_or(&change.form.icon)
                .to_string(),
            nameless: false,
        }
    }
}

/// What a Back or an Esc did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backed {
    /// One page back; the page that was left is gone.
    Moved,
    /// The first page: the way closes.
    Closes,
}

/// The state of the way. The pages it has come through, the search field of
/// the first page, which tab of "What should it open?" is shown, and the
/// button made so far.
#[derive(Debug)]
pub struct Way {
    pages: Vec<Page>,
    /// The last move was a Back: the page comes in from the left.
    pub backwards: bool,
    /// The button has been added and is flying out of this sheet: its place in the
    /// sheet stays empty while the sheet fades.
    pub flying: bool,
    /// The search field, and what is typed in it.
    pub field: Field,
    /// What the search found, kept while the query and the list stay.
    pub results: Search,
    pub tab: Tab,
    /// The button as far as it is made, from the choice to "Add to my deck".
    pub made: Option<Made>,
    /// The second button of "Two buttons", made beside `made`: added with it, and undone with it.
    pub also: Option<Made>,
    /// What the control of a level on the last page shows this frame: what the PC has, or a word.
    pub level_says: Option<crate::buttons::controls::Shown>,
    /// The search of "Choose a picture".
    pub pictures: Field,
    /// The watch of "Show on and off", while its page is shown.
    pub teach: Option<Teach>,
    /// What the page "Press the keys now" has recorded, and whether it listens.
    pub keys: Recorder,
    /// The recorder is to take the keyboard when the page opens.
    pub focus_keys: bool,
    /// Why the last step could not be taken, said on the sheet.
    pub note: Option<String>,
    /// The name field of a nameless button is to take the keyboard, its words selected.
    pub name_focus: bool,
    /// "Add to my deck" is to take the keyboard when the last page opens, so that Enter adds the button.
    pub focus_add: bool,
    /// The search of "Choose a picture" is to take the keyboard when the page opens.
    pub focus_search: bool,
    /// The last "Try it": what it started, or that it asked first.
    pub tried: Tried,
    /// What the try shows under the sentence, worked out from the run each frame.
    pub shown: Option<Outcome>,
    /// The line a try adds after "It worked." for a mic of one program that is not recording.
    pub shown_next: Option<&'static str>,
    /// The text of the script editor. It is kept across pages, Back included.
    pub script: String,
    /// The editor of the script that turns it off.
    pub off_script: String,
    /// "Larger" is open: the script editor fills the page, and Esc closes it first.
    pub script_large: bool,
    /// The script editor is to take the keyboard when its page opens.
    pub focus_script: bool,
    /// The button made before "This is your button" was left: what was set on it
    /// comes back with the next one.
    dropped: Option<Made>,
    /// The path typed where there is no file window, and whether its field takes the keyboard.
    pub path: String,
    pub focus_path: bool,
    /// The stored button this way changes, while it is open from its Change.
    pub change: Option<change::Change>,
    /// The field's text is selected when its page opens, so that it is typed over.
    pub select_field: bool,
    /// The Music tile already on the open deck, when there is one: "Music on your deck" leads to it.
    pub here: Option<String>,
    /// "In which program?" has just opened: which programs use the mic is read once, then.
    pub mic_wanted: bool,
    /// The web app whose browser was picked for a volume or a mic.
    pub inside: Option<level::Inside>,
    /// The name of a one of a few output being changed in its field, for the made button.
    pub name_edit: Option<few_pick::NameEdit>,
}

/// The state of "Try it" on the last page.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Tried {
    /// Nothing tried yet, or the last try has been cleared.
    #[default]
    Nothing,
    /// The button asks first: the question shows in place of the try.
    Asking,
    /// The run that the try started, by its id.
    Run(String),
    /// The try did not start, and why.
    Refused(Outcome),
}

impl Way {
    /// The way opens on "What should your button do?", with the search of the
    /// person's folders as it is read when the way opens.
    pub fn open(field: Field, results: Search) -> Self {
        Self {
            pages: vec![Page::What],
            backwards: false,
            flying: false,
            field,
            results,
            tab: Tab::Programs,
            made: None,
            also: None,
            level_says: None,
            pictures: Field::default(),
            teach: None,
            keys: Recorder::default(),
            focus_keys: false,
            note: None,
            name_focus: false,
            focus_add: false,
            focus_search: false,
            tried: Tried::Nothing,
            shown: None,
            shown_next: None,
            script: String::new(),
            off_script: String::new(),
            script_large: false,
            dropped: None,
            focus_script: false,
            path: String::new(),
            focus_path: false,
            change: None,
            select_field: false,
            here: None,
            mic_wanted: false,
            inside: None,
            name_edit: None,
        }
    }

    /// The way that opens on `page` alone, for the stored button as it is now:
    /// Esc closes it and leaves the button as it was.
    fn over(change: change::Change, mut field: Field, results: Search, page: Page) -> Self {
        // The page has no search: the first frame must not drop typed text.
        field.fresh = false;
        let mut way = Self::open(field, results);
        way.made = Some(Made::of_change(&change));
        way.pages = Vec::new();
        way.change = Some(change);
        way.forward(page);
        way
    }

    /// "Show it once" on a stored button: the watch is the only page. The caller
    /// starts it (`teach`), which needs the PC's looks.
    pub fn showing_once(change: change::Change, field: Field, results: Search) -> Self {
        Self::over(change, field, results, Page::Teach)
    }

    /// "Change" of the script that turns a stored button off.
    pub fn writing_off(change: change::Change, field: Field, results: Search) -> Self {
        Self::over(change, field, results, Page::OffScript)
    }

    /// "Use it as a wheel" switched on for stored keys: the keys for turning left.
    pub fn turning_left(change: change::Change, field: Field, results: Search) -> Self {
        let right = change.form.chord.clone();
        Self::over(change, field, results, Page::WheelLeft(right))
    }

    /// The way that "More" opens in the column: "Choose a picture" alone, for the
    /// stored button as it is now. Esc closes it; a picture chosen is the caller's
    /// to store (`Step::Picture`).
    pub fn picturing(change: change::Change, mut field: Field, results: Search) -> Self {
        // Opened by a press, not by a key typed: nothing typed is dropped on the first frame.
        field.fresh = false;
        let mut way = Self::open(field, results);
        way.pages = vec![Page::Pictures];
        way.made = Some(Made::of_change(&change));
        way.focus_search = true;
        way.change = Some(change);
        way
    }

    /// The way that "Change" of a program option opens in the column: "In which
    /// program?" alone, for the stored button as it is now. Esc closes it; the
    /// program chosen is the caller's to store (`Step::OnlyIn`).
    pub fn choosing_program(
        change: change::Change,
        kind: OneOf,
        mut field: Field,
        results: Search,
    ) -> Self {
        // Opened by a press, not by a key typed: nothing typed is dropped on the first frame.
        field.fresh = false;
        let mut way = Self::open(field, results);
        way.pages = vec![Page::ProgramOf(kind)];
        way.made = Some(Made::of_change(&change));
        way.focus_search = true;
        way.mic_wanted = true;
        way.change = Some(change);
        way
    }

    /// The way that Change opens on a stored button: the page of its kind, with
    /// the button as it is now (its look, and the page's own answer marked
    /// "Now"). The first page is behind it, for Back. Nothing is stored here.
    pub fn changing(change: change::Change, mut field: Field, results: Search) -> Self {
        let (page, tab) = change::page_of_change(&change);
        // Only the address page has a search field to take the first frame; any
        // other page would keep the flag and drop what is typed.
        if page != Page::Open {
            field.fresh = false;
        }
        let mut way = Self::open(field, results);
        way.tab = tab.unwrap_or(Tab::Programs);
        way.made = Some(Made::of_change(&change));
        match change.choice {
            Choice::Website => {
                way.field.query.clone_from(&change.form.url);
                way.select_field = true;
            }
            Choice::Script => way.script.clone_from(&change.form.script),
            _ => {}
        }
        // The keys page starts with the program the keys go to, and with the
        // keys as they are; a wheel's with its keys for turning right.
        let page = match page {
            Page::Keys { .. } => Page::Keys {
                only: change.form.to.as_ref().map(Only::of),
                then: change.form.level.as_ref().map(|_| Then::Wheel),
            },
            other => other,
        };
        let recorded = match change.form.level.as_ref() {
            Some(level) => level.right.clone(),
            None => change.form.chord.clone(),
        };
        way.change = Some(change);
        way.forward(page.clone());
        if matches!(page, Page::Keys { .. }) {
            way.keys = Recorder::with_keys(recorded);
        }
        way
    }

    /// The page shown now.
    pub fn page(&self) -> &Page {
        self.pages.last().unwrap_or(&Page::What)
    }

    /// The page under the one shown: where Back goes.
    pub fn under(&self) -> Option<&Page> {
        self.pages.iter().rev().nth(1)
    }

    /// The keys page is now for `only`: the program its keys go to, or everywhere.
    pub fn keys_only(&mut self, only: Option<Only>) {
        if let Some(Page::Keys { only: kept, .. }) = self.pages.last_mut() {
            *kept = only;
        }
    }

    /// How many pages the way has come through, the first included.
    pub fn depth(&self) -> usize {
        self.pages.len()
    }

    /// The step of the page shown, of the three the way has: "What should your
    /// button do?" is the first, the pages that answer it the second, and "This
    /// is your button" with its pictures the third, however short the way.
    pub fn step(&self) -> usize {
        match self.page() {
            Page::What => 1,
            Page::Last | Page::Pictures | Page::VolumeOf => 3,
            Page::ProgramOf(OneOf::Mic) => 3,
            _ => 2,
        }
    }

    /// Goes on to `page`; the page it came from stays under it for Back.
    pub fn forward(&mut self, page: Page) {
        self.name_edit = None;
        self.focus_search = page == Page::Pictures;
        self.focus_keys = matches!(page, Page::Keys { .. } | Page::WheelLeft(_));
        self.focus_script = matches!(page, Page::Script | Page::OffScript);
        self.focus_path = matches!(page, Page::Path(_));
        self.mic_wanted = matches!(page, Page::ProgramOf(_) | Page::VolumeOf);
        self.script_large = false;
        // The script for off is edited as the button has it.
        if page == Page::OffScript {
            self.off_script = self
                .made
                .as_ref()
                .map(|made| crate::buttons::switch_form::off_script(&made.form))
                .unwrap_or_default();
        }
        if matches!(page, Page::ProgramOf(_)) {
            // The search of the programs starts empty, not with the words of the first page.
            self.field.query.clear();
            self.field.at = 0;
        }
        if self.focus_keys {
            // A wheel that is changed starts with its keys for turning left.
            let left = match (&page, self.change.as_ref()) {
                (Page::WheelLeft(_), Some(change)) => change.form.level.as_ref(),
                _ => None,
            };
            self.keys = match left {
                Some(level) => Recorder::with_keys(level.left.clone()),
                None => Recorder::listening(),
            };
        }
        // A button that has its name goes to its last page with Add to my deck in the keyboard.
        self.focus_add =
            page == Page::Last && self.made.as_ref().is_some_and(|made| !made.nameless);
        self.pages.push(page);
        self.backwards = false;
    }

    /// Goes back one page. On the first page there is no page to go back to:
    /// the way closes, and nothing is changed. Leaving "This is your button" for
    /// the page before forgets the button made: it was not added.
    pub fn back(&mut self) -> Backed {
        if self.pages.len() < 2 {
            return Backed::Closes;
        }
        self.name_edit = None;
        match self.pages.pop() {
            Some(Page::Last) => {
                self.dropped = self.made.take();
                self.also = None;
            }
            // Leaving the watch ends it: its looks stop with it.
            Some(Page::Teach) => self.teach = None,
            _ => {}
        }
        self.backwards = true;
        Backed::Moved
    }

    /// The colour chosen on the last page: it is the colour of both buttons of
    /// "Two buttons"; a name and a picture are the shown button's only.
    pub fn set_colour(&mut self, colour: &str) {
        if let Some(made) = self.made.as_mut() {
            made.form.colour = colour.to_string();
        }
        if let Some(second) = self.also.as_mut() {
            second.form.colour = colour.to_string();
        }
    }

    /// The button is made: its choice and form. Only the last one made counts.
    /// The picture it has now is the one it starts with, and a button that
    /// nobody could name asks for its name.
    pub fn choose(&mut self, choice: Choice, form: MacroForm) {
        // What was set on a button made before comes along: Back loses nothing.
        let before = self.made.take().or_else(|| self.dropped.take());
        let made = match before {
            Some(before) => before.remade(choice, form),
            None => Made::new(choice, form),
        };
        self.name_focus = made.nameless;
        self.tried = Tried::Nothing;
        self.shown = None;
        self.made = Some(made);
    }
}

#[cfg(test)]
mod control_tests;
#[cfg(test)]
mod convert_tests;
#[cfg(test)]
mod state_tests;
