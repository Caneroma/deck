//! "What should it do?": the second page of "Sound and mic", in three groups:
//! "Louder and quieter" (the levels this PC offers: the
//! PC's volume, one program's volume, the mic's level), two to a line; "On and
//! off" (the mic and the sound), two to a line; and "Music and videos", three to a
//! line. A group that has no tile is not shown. The tiles come from the search's
//! table (`results::THINGS`); a press makes the button of the tile at once, or
//! goes to the tile's own page.

use eframe::egui::{Id, Rect, Sense, Ui, pos2, vec2};

use super::change::{self, Change};
use super::few_pick;
use super::level;
use super::parts::{self, Label, Pic, row, scrolled};
use super::reach::{self, Reach};
use super::results::{self, Thing};
use super::sheet::Step;
use super::what;
use deck_host::macros::level::LevelOf;

pub const TITLE: &str = "What should it do?";
/// The levels of "Louder and quieter", in order.
const LEVELS: [LevelOf; 3] = [LevelOf::Pc, LevelOf::Program, LevelOf::Mic];
/// The tiles of "On and off": the mic and the sound.
const ON_AND_OFF: [&str; 2] = ["Mute my mic", "Mute the sound"];
/// The tiles of "Music and videos": the Music tile first, over the whole width, then the keys.
const MUSIC: [&str; 4] = [
    results::MUSIC_TITLE,
    "Play and pause",
    "Next song",
    "Previous song",
];
const GROUP_GAP: f32 = 16.0;
const HEADING_HEIGHT: f32 = 20.0;
const HEADING_BELOW: f32 = 9.0;
const TILE_GAP: f32 = 11.0;
const TILE_HEIGHT: f32 = 60.0;
const TWO: usize = 2;
const THREE: usize = 3;

/// The tiles of a group, in the order of `titles`, from the search's table.
pub(super) fn things(titles: &[&str]) -> Vec<&'static Thing> {
    titles
        .iter()
        .filter_map(|title| results::THINGS.iter().find(|thing| thing.title == *title))
        .collect()
}

/// Whether a tile takes a line of its own, over the whole width.
fn is_wide(thing: &Thing) -> bool {
    thing.title == results::MUSIC_TITLE
}

/// The tiles of a group in lines of `columns`; a wide tile has a line of its own.
fn lines<'a>(tiles: &'a [&'static Thing], columns: usize) -> Vec<&'a [&'static Thing]> {
    let mut lines = Vec::new();
    let mut start = 0;
    while start < tiles.len() {
        let mut end = start + 1;
        if !is_wide(tiles[start]) {
            while end < tiles.len() && end - start < columns && !is_wide(tiles[end]) {
                end += 1;
            }
        }
        lines.push(&tiles[start..end]);
        start = end;
    }
    lines
}

/// The groups of the page that have a tile: the heading, its tiles and how many
/// stand in a line. What this PC does not offer is not in a group.
pub(super) fn groups_for(reach: Reach) -> Vec<(&'static str, Vec<&'static Thing>, usize)> {
    let mut levels: Vec<&str> = LEVELS
        .iter()
        .filter(|of| level::offered(**of, reach.levels))
        .map(|of| level::tile_title(*of))
        .collect();
    // "Speakers or headset" comes after the levels, where the PC lists outputs.
    if reach.levels.few {
        levels.push(few_pick::TILE);
    }
    [
        ("Louder and quieter", things(&levels), TWO),
        ("On and off", things(&ON_AND_OFF), TWO),
        ("Music and videos", things(&MUSIC), THREE),
    ]
    .into_iter()
    .filter(|(_, tiles, _)| !tiles.is_empty())
    .collect()
}

/// Shows the page in `ask`, above `foot`. Returns the step of a press on a tile.
/// `here` is the Music tile the open deck has already, if it has one.
pub fn show(
    ui: &mut Ui,
    ask: Rect,
    foot: Rect,
    change: Option<&Change>,
    here: Option<&str>,
) -> Step {
    let title = parts::title(ui, ask, TITLE);
    let body = Rect::from_min_max(
        pos2(ask.left(), ask.top() + title + GROUP_GAP),
        pos2(ask.right(), foot.top() - 8.0 - parts::ROOM),
    );
    let mut step = Step::Stay;
    scrolled(ui, body, |ui| {
        for (index, (heading, tiles, columns)) in groups_for(reach::now()).into_iter().enumerate() {
            if index > 0 {
                ui.add_space(GROUP_GAP);
            }
            let (at, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), HEADING_HEIGHT), Sense::hover());
            parts::heading(ui.painter(), at.left_top(), heading);
            ui.add_space(HEADING_BELOW);
            if let Some(pressed) = tiles_of(ui, &tiles, columns, change, here) {
                step = pressed;
            }
        }
        Step::Stay
    });
    step
}

/// One group's tiles, in lines of `columns`. Returns the step of the tile pressed.
fn tiles_of(
    ui: &mut Ui,
    tiles: &[&'static Thing],
    columns: usize,
    change: Option<&Change>,
    here: Option<&str>,
) -> Option<Step> {
    let painter = ui.painter().clone();
    let mic = reach::now().mic;
    let mut pressed = None;
    for line in lines(tiles, columns) {
        let across = if is_wide(line[0]) { 1 } else { columns };
        let width = (ui.available_width() - TILE_GAP * (across as f32 - 1.0)) / across as f32;
        let height = line
            .iter()
            .map(|thing| parts::tile_height(&painter, &label(thing, mic, here), width))
            .fold(TILE_HEIGHT, f32::max);
        let cells = row(ui, across, height, TILE_GAP);
        for (thing, cell) in line.iter().zip(cells) {
            let id = Id::NULL.with(("way-sound", thing.title));
            let mut words = label(thing, mic, here);
            words.key = change.and_then(|change| {
                change::now_of(&results::thing_found(thing), Some(change)).then_some("Now")
            });
            if parts::tile(
                ui,
                cell,
                id,
                &words,
                Pic::Symbol(thing.picture),
                thing.colour,
                None,
            ) {
                pressed = Some(what::take_at(&results::thing_found(thing), here));
            }
        }
        ui.add_space(TILE_GAP);
    }
    pressed
}

/// The words of a tile: its title and the line under it, as the page shows them.
fn label(thing: &Thing, mic: bool, here: Option<&str>) -> Label<'static> {
    Label {
        title: thing.title,
        line: if thing.title == results::MUSIC_TITLE && here.is_some() {
            Some(results::ALREADY_LINE)
        } else {
            line_of(thing.title, mic)
        },
        key: None,
    }
}

/// The line under a tile of this page: the mic says that it can be one program's
/// where this PC can do that (`mic`), else it and the sound say what the button
/// shows, "Play and pause" says it is for music and videos, and the next and the
/// previous song have none. The search says more; the page says only this.
fn line_of(title: &str, mic: bool) -> Option<&'static str> {
    match title {
        "Mute my mic" if mic => Some("Everywhere, or only in one program"),
        "Mute my mic" | "Mute the sound" => Some("The button shows if it is on"),
        "Play and pause" => Some("Music and videos"),
        results::MUSIC_TITLE => Some("What is playing, with its buttons"),
        title if title == few_pick::TILE => Some(few_pick::TILE_LINE),
        _ => LEVELS
            .iter()
            .find(|of| level::tile_title(**of) == title)
            .map(|of| level::tile_line(*of)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deck_host::levels::Offers;

    #[test]
    fn the_tiles_of_the_page_have_the_lines_of_the_mock_up() {
        assert_eq!(
            line_of("Mute my mic", false),
            Some("The button shows if it is on")
        );
        assert_eq!(
            line_of("Mute the sound", true),
            Some("The button shows if it is on")
        );
        assert_eq!(line_of("Play and pause", true), Some("Music and videos"));
        assert_eq!(line_of("Next song", true), None);
        assert_eq!(line_of("Previous song", true), None);
    }

    /// Muting the mic in one program is an option of "Mute my mic": its line says
    /// so where this PC can do it.
    #[test]
    fn the_mic_tile_says_one_program_only_where_the_mic_works() {
        assert_eq!(
            line_of("Mute my mic", true),
            Some("Everywhere, or only in one program")
        );
    }

    fn headings(groups: &[(&'static str, Vec<&'static Thing>, usize)]) -> Vec<&'static str> {
        groups.iter().map(|(heading, _, _)| *heading).collect()
    }

    fn titles_under(
        groups: &[(&'static str, Vec<&'static Thing>, usize)],
        heading: &str,
    ) -> Vec<&'static str> {
        groups
            .iter()
            .find(|(words, _, _)| *words == heading)
            .map(|(_, tiles, _)| tiles.iter().map(|thing| thing.title).collect())
            .unwrap_or_default()
    }

    /// The page's groups hold the tiles, in their order, where this PC offers them.
    #[test]
    fn the_groups_hold_the_mock_up_tiles_in_its_order() {
        let groups = groups_for(Reach {
            keys: true,
            mic: true,
            levels: all_offered(),
        });
        assert_eq!(
            headings(&groups),
            ["Louder and quieter", "On and off", "Music and videos"]
        );
        assert_eq!(
            titles_under(&groups, "Louder and quieter"),
            [
                "Volume of the PC",
                "Volume of one program",
                "How loud my mic is"
            ]
        );
        assert_eq!(
            titles_under(&groups, "On and off"),
            ["Mute my mic", "Mute the sound"]
        );
        assert_eq!(
            titles_under(&groups, "Music and videos"),
            [
                "Music on your deck",
                "Play and pause",
                "Next song",
                "Previous song"
            ]
        );
        assert_eq!(groups[0].2, 2);
        assert_eq!(groups[1].2, 2);
        assert_eq!(groups[2].2, 3);
    }

    /// What this PC does not offer is not on the page, and a group with nothing in it has no heading.
    #[test]
    fn what_this_pc_does_not_offer_is_not_on_the_page() {
        let none = groups_for(Reach {
            keys: true,
            mic: true,
            levels: Offers::default(),
        });
        assert_eq!(headings(&none), ["On and off", "Music and videos"]);
        let only_pc = groups_for(Reach {
            keys: true,
            mic: true,
            levels: Offers {
                pc: true,
                ..Offers::default()
            },
        });
        assert_eq!(
            titles_under(&only_pc, "Louder and quieter"),
            ["Volume of the PC"]
        );
    }

    fn all_offered() -> Offers {
        Offers {
            pc: true,
            mic: true,
            program: true,
            light: true,
            keys: false,
            few: false,
        }
    }

    /// The Music tile is one line of its own, and the keys follow it in lines of three.
    #[test]
    fn the_music_tile_is_a_line_of_its_own_before_the_keys() {
        let tiles = things(&MUSIC);
        let split: Vec<usize> = lines(&tiles, 3).iter().map(|line| line.len()).collect();
        assert_eq!(split, [1, 3]);
    }

    #[test]
    fn the_level_tiles_have_their_lines_of_the_mock_up() {
        assert_eq!(
            line_of("Volume of the PC", true),
            Some("As a wheel, a slider or two buttons")
        );
        assert_eq!(
            line_of("Volume of one program", true),
            Some("Experimental. Game louder, voice chat quieter")
        );
        assert_eq!(
            line_of("How loud my mic is", true),
            Some("As a wheel or a slider")
        );
    }
}
