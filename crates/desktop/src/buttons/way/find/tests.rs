use super::*;
use crate::buttons::way::reach::NOT_OFFERED;

/// Keys and a mic of one program are both offered, as on a PC where both work.
const BOTH: Reach = Reach {
    keys: true,
    mic: true,
    levels: NOT_OFFERED,
};
use crate::buttons::way::{Only, Then};

use deck_host::macros::MacroKind;
use deck_host::programs::OPENER;

use crate::macros::colour::SWATCHES;
use crate::macros::command_line::join_line;

/// A folder path that is absolute on this PC.
fn absolute(rest: &str) -> String {
    if cfg!(windows) {
        format!(r"C:\{}", rest.replace('/', r"\"))
    } else {
        format!("/{rest}")
    }
}

fn program(name: &str) -> Program {
    Program {
        name: name.into(),
        command: format!("/opt/sample/{}", name.to_lowercase().replace(' ', "-")),
        ..Program::default()
    }
}

fn program_also(name: &str, also: &str) -> Program {
    Program {
        also: also.into(),
        ..program(name)
    }
}

fn titles(found: &[Found]) -> Vec<&str> {
    found.iter().map(|f| f.title.as_str()).collect()
}

fn form_of(found: &Found) -> &MacroForm {
    match &found.lead {
        Lead::Form(form) => form,
        other => panic!("expected a form, found {other:?}"),
    }
}

fn page_of(found: &Found) -> &Page {
    match &found.lead {
        Lead::Page(page) => page,
        other => panic!("expected a page, found {other:?}"),
    }
}

fn everything(query: &str, programs: &[Program]) -> Vec<Found> {
    find_in(query, programs, &[], Scope::Everything, BOTH)
}

fn openable(query: &str, programs: &[Program]) -> Vec<Found> {
    find_in(query, programs, &[], Scope::Openable, BOTH)
}

#[test]
fn nothing_typed_or_only_spaces_finds_nothing() {
    let list = [program("Sample Player")];
    assert!(everything("", &list).is_empty());
    assert!(everything("   ", &list).is_empty());
    assert!(openable("\t \n", &list).is_empty());
}

#[test]
fn a_query_that_matches_nothing_finds_nothing() {
    assert!(everything("zzqx", &[program("Sample Player")]).is_empty());
}

#[test]
fn a_whole_address_comes_first_and_leads_to_a_website_button() {
    let found = everything("example.com", &[]);
    let first = &found[0];
    assert_eq!(first.title, "Open example.com");
    assert_eq!(first.line, "In your browser");
    assert_eq!(first.picture, Picture::Symbol("globe"));
    let form = form_of(first);
    assert_eq!(form.kind, MacroKind::Url);
    assert_eq!(form.url, "https://example.com");
    assert_eq!(form.label, "Example");
    assert_eq!(openable("example.com", &[])[0].line, "In your browser");
}

#[test]
fn an_address_in_full_keeps_its_scheme_and_path() {
    let found = everything("https://example.com/a?b=1", &[]);
    assert_eq!(form_of(&found[0]).url, "https://example.com/a?b=1");
}

#[test]
fn an_address_the_host_refuses_or_that_is_not_a_whole_name_is_not_offered() {
    for query in [
        "ftp://example.com",
        "my site.com",
        "localhost",
        "a.b",
        "192.168.0.5",
        "example.com:8080",
        "https://",
        "example.",
    ] {
        let found = everything(query, &[]);
        assert!(
            !found.iter().any(|f| f.line == "In your browser"),
            "{query:?} is offered as a website"
        );
    }
}

#[test]
fn a_known_website_is_found_by_its_name_with_its_own_picture_and_address() {
    let found = everything("youtube", &[]);
    assert_eq!(titles(&found), ["Open YouTube"]);
    assert_eq!(found[0].line, "youtube.com");
    assert_eq!(found[0].picture, Picture::Symbol("youtube-logo"));
    assert_eq!(form_of(&found[0]).url, "https://youtube.com");
    assert_eq!(form_of(&found[0]).label, "YouTube");
}

#[test]
fn a_typed_address_of_a_known_website_gives_the_same_name_and_picture() {
    let found = everything("youtube.com", &[]);
    assert_eq!(titles(&found), ["Open youtube.com"]);
    assert_eq!(
        found[0].picture,
        Picture::Symbol("globe"),
        "the result shows the globe"
    );
    assert_eq!(form_of(&found[0]).label, "YouTube");
    assert_eq!(
        form_of(&found[0]).icon,
        ":youtube-logo",
        "the button takes the site's picture"
    );
}

#[test]
fn a_website_from_the_table_is_found_by_part_of_its_name() {
    let found = openable("git", &[]);
    assert_eq!(titles(&found), ["Open GitHub"]);
    assert_eq!(found[0].line, "github.com");
    assert_eq!(form_of(&found[0]).url, "https://github.com");
}

#[test]
fn programs_found_by_the_start_of_their_name_come_before_those_found_by_a_word() {
    let list = [program("Music Player"), program("Player")];
    let found = openable("play", &list);
    assert_eq!(titles(&found), ["Open Player", "Open Music Player"]);
}

#[test]
fn programs_found_by_their_other_words_come_last_and_lead_to_a_program_button() {
    let list = [program_also("Sample", "chat voice")];
    let found = openable("voice", &list);
    assert_eq!(titles(&found), ["Open Sample"]);
    assert_eq!(found[0].picture, Picture::Program(0));
    assert_eq!(found[0].line, "Program");
    let form = form_of(&found[0]);
    assert_eq!(form.kind, MacroKind::Command);
    assert_eq!(form.program, join_line("/opt/sample/sample", &[]));
    assert_eq!(form.label, "Sample");
}

#[test]
fn programs_with_the_same_fit_keep_the_order_of_the_list() {
    let list = [
        program("Calculator"),
        program("Calendar"),
        program("Chromium"),
    ];
    assert_eq!(
        titles(&openable("cal", &list)),
        ["Open Calculator", "Open Calendar"]
    );
}

#[test]
fn a_program_and_a_website_with_the_same_name_are_both_offered_program_first() {
    let list = [program("YouTube")];
    let found = everything("youtube", &list);
    assert_eq!(titles(&found)[..2], ["Open YouTube", "Open YouTube"]);
    assert_eq!(found[0].picture, Picture::Program(0));
    assert_eq!(found[0].line, "Program");
    assert_eq!(found[1].picture, Picture::Symbol("youtube-logo"));
    assert_eq!(found[1].line, "youtube.com");
}

#[test]
fn every_word_of_the_query_has_to_fit() {
    let list = [program("Sample Player"), program("Sample Tool")];
    assert_eq!(
        titles(&openable("sample player", &list)),
        ["Open Sample Player"]
    );
}

#[test]
fn capitals_accents_and_umlauts_do_not_count() {
    let list = [program("Müller Notes")];
    assert_eq!(titles(&openable("MULLER", &list)), ["Open Müller Notes"]);
    assert_eq!(titles(&openable("müller", &list)), ["Open Müller Notes"]);
    assert_eq!(titles(&openable("notes", &list)), ["Open Müller Notes"]);
}

#[test]
fn devanagari_script_is_searched_as_typed() {
    let list = [program("नोट्स"), program("दस्तावेज़")];
    assert_eq!(titles(&openable("नोट", &list)), ["Open नोट्स"]);
    assert_eq!(titles(&openable("दस्ता", &list)), ["Open दस्तावेज़"]);
}

#[test]
fn the_folders_of_the_person_are_found_by_name_and_lead_to_a_folder_button() {
    let folders = [PersonFolder {
        icon: "desktop",
        colour: SWATCHES[4],
        path: PathBuf::from(absolute("home/pretend/Desktop")),
    }];
    let found = find_in("desk", &[], &folders, Scope::Openable, BOTH);
    assert_eq!(titles(&found), ["Open Desktop"]);
    assert_eq!(found[0].line, "Folder");
    assert_eq!(found[0].picture, Picture::Symbol("desktop"));
    assert_eq!(found[0].colour, SWATCHES[4]);
    let form = form_of(&found[0]);
    assert_eq!(form.kind, MacroKind::Command);
    assert_eq!(
        form.program,
        join_line(OPENER, &[absolute("home/pretend/Desktop")])
    );
    assert_eq!(form.label, "Desktop");
    assert_eq!(form.icon, ":desktop");
}

#[test]
fn a_folder_that_is_not_on_this_pc_is_not_offered() {
    assert!(find_in("desk", &[], &[], Scope::Openable, BOTH).is_empty());
}

#[test]
fn the_person_folders_that_are_read_are_folders_that_are_there() {
    for folder in person_folders() {
        assert!(folder.path.is_dir(), "{}", folder.path.display());
        assert!(!folder.path.file_name().unwrap().is_empty());
    }
}

#[test]
fn mute_finds_the_mic_and_the_sound_in_that_order() {
    let found = everything("mute", &[]);
    assert_eq!(titles(&found), ["Mute my mic", "Mute the sound"]);
    assert_eq!(form_of(&found[0]).kind, MacroKind::Mic);
    assert_eq!(form_of(&found[1]).kind, MacroKind::Sound);
}

#[test]
fn the_music_keys_are_found_and_lead_to_their_keys() {
    let found = everything("next", &[]);
    assert_eq!(titles(&found), ["Next song"]);
    assert_eq!(form_of(&found[0]).chord, ["next_track"]);
    assert_eq!(form_of(&found[0]).kind, MacroKind::Hotkey);
}

#[test]
fn louder_and_quieter_are_two_buttons_on_the_volume_keys() {
    let louder = everything("louder", &[]);
    assert_eq!(titles(&louder), ["Louder"]);
    assert_eq!(form_of(&louder[0]).chord, ["volume_up"]);
    let quieter = everything("quieter", &[]);
    assert_eq!(titles(&quieter), ["Quieter"]);
    assert_eq!(form_of(&quieter[0]).chord, ["volume_down"]);
    assert_eq!(form_of(&quieter[0]).label, "Quieter");
}

#[test]
fn the_pc_things_are_found_and_lead_to_their_buttons() {
    let lock = everything("lock", &[]);
    assert_eq!(titles(&lock), ["Lock it"]);
    assert_eq!(form_of(&lock[0]).kind, MacroKind::Lock);
    assert_eq!(form_of(&lock[0]).label, "Lock");
    assert_eq!(lock[0].picture, Picture::Symbol("lock-simple"));

    let sleep = everything("sleep", &[]);
    assert_eq!(titles(&sleep), ["Put it to sleep"]);
    assert_eq!(form_of(&sleep[0]).kind, MacroKind::Sleep);
    assert!(form_of(&sleep[0]).confirm, "sleep asks first");

    let shot = everything("screenshot", &[]);
    assert_eq!(titles(&shot), ["Take a screenshot"]);
    assert_eq!(form_of(&shot[0]).chord, ["print_screen"]);
}

#[test]
fn the_common_keys_are_found_by_name_and_carry_their_keys() {
    let copy = everything("copy", &[]);
    assert_eq!(titles(&copy), ["Copy"]);
    assert_eq!(form_of(&copy[0]).chord, ["ctrl", "c"]);
    assert_eq!(form_of(&copy[0]).label, "Copy");
    assert_eq!(copy[0].line, "Ctrl + C");

    let switch = everything("switch window", &[]);
    assert_eq!(titles(&switch), ["Switch window"]);
    assert_eq!(form_of(&switch[0]).chord, ["alt", "tab"]);

    let close = everything("close", &[]);
    assert_eq!(form_of(&close[0]).chord, ["alt", "f4"]);
}

#[test]
fn press_keys_and_run_a_script_lead_to_their_pages() {
    let keys = |then| Page::Keys { only: None, then };
    let press = everything("press keys", &[]);
    assert_eq!(titles(&press)[0], "Press keys");
    assert_eq!(page_of(&press[0]), &keys(None));
    assert_eq!(press[0].line, "Any shortcut");

    let script = everything("script", &[]);
    assert_eq!(titles(&script), ["Run a script"]);
    assert_eq!(page_of(&script[0]), &Page::Script);
}

/// What shows on and off and what is a wheel are options of a keys button, so
/// their words lead to the keys, with the option to follow.
#[test]
fn the_words_of_an_option_lead_to_the_keys_with_that_option() {
    let keys = |then| Page::Keys { only: None, then };
    for query in ["on and off", "toggle", "dictation", "vpn", "recording"] {
        let found = everything(query, &[]);
        assert_eq!(page_of(&found[0]), &keys(Some(Then::OnOff)), "{query}");
    }
    let wheels = Reach {
        levels: deck_host::levels::Offers {
            keys: true,
            ..NOT_OFFERED
        },
        ..BOTH
    };
    for query in ["wheel", "zoom", "scroll"] {
        let found = find_in(query, &[], &[], Scope::Everything, wheels);
        assert!(
            found
                .iter()
                .any(|one| one.lead == Lead::Page(keys(Some(Then::Wheel)))),
            "{query}"
        );
    }
}

#[test]
fn the_openable_scope_offers_only_programs_websites_and_folders() {
    let list = [program("Sample Player")];
    assert_eq!(titles(&openable("sample", &list)), ["Open Sample Player"]);
    assert!(openable("mute", &list).is_empty());
    assert!(openable("lock", &list).is_empty());
    assert!(openable("press keys", &list).is_empty());
}

#[test]
fn a_program_found_by_the_start_of_its_name_offers_mute_my_mic_and_keys_in_it() {
    let list = [program("Sample Player")];
    let found = find_in("sam", &list, &[], Scope::Everything, BOTH);
    assert_eq!(
        titles(&found),
        [
            "Open Sample Player",
            "Mute my mic in Sample Player",
            "Press keys in Sample Player"
        ]
    );
    let command = list[0].command.clone();
    let mic = form_of(&found[1]);
    assert_eq!(mic.kind, MacroKind::Mic);
    assert_eq!(
        mic.of,
        Some(deck_host::macros::KeysTo {
            command: command.clone(),
            args: Vec::new(),
        }),
        "the mic is the one of the program's own recordings"
    );
    assert_eq!(found[1].line, crate::buttons::way::parts::EXPERIMENTAL);
    assert_eq!(
        page_of(&found[2]),
        &Page::Keys {
            only: Some(Only {
                name: "Sample Player".into(),
                to: deck_host::macros::KeysTo {
                    command,
                    args: Vec::new(),
                },
            }),
            then: None,
        },
        "the keys page carries the program the keys go to"
    );
}

#[test]
fn only_the_first_program_found_by_its_name_start_gets_the_program_pages() {
    let list = [program("Sample Player"), program("Sample Notes")];
    let found = find_in("sam", &list, &[], Scope::Everything, BOTH);
    let in_pages: Vec<&str> = titles(&found)
        .into_iter()
        .filter(|t| t.contains(" in Sample"))
        .collect();
    assert_eq!(
        in_pages,
        [
            "Mute my mic in Sample Player",
            "Press keys in Sample Player"
        ],
        "the mic and the keys, for the first program found"
    );
}

#[test]
fn the_program_pages_need_two_letters_and_a_name_start() {
    let by_word = [program_also("Chat Room", "discord")];
    let found = find_in("discord", &by_word, &[], Scope::Everything, BOTH);
    assert!(!titles(&found).iter().any(|t| t.contains(" in ")));

    let list = [program("Sample Player")];
    let one = find_in("s", &list, &[], Scope::Everything, BOTH);
    assert!(!titles(&one).iter().any(|t| t.contains(" in ")));
}

#[test]
fn the_program_pages_are_not_in_the_openable_scope() {
    let list = [program("Sample Player")];
    assert!(
        !titles(&openable("sam", &list))
            .iter()
            .any(|t| t.contains(" in "))
    );
}

#[test]
fn at_most_nine_results_and_the_first_is_the_one_enter_takes() {
    let list: Vec<Program> = (1..=12).map(|n| program(&format!("Alpha {n}"))).collect();
    let found = openable("alpha", &list);
    assert_eq!(found.len(), 9);
    assert_eq!(found[0].title, "Open Alpha 1");
    assert_eq!(everything("alpha", &list).len(), 9);
}

#[test]
fn a_very_long_query_finds_within_the_limit_and_does_not_panic() {
    let long = "a".repeat(2000);
    let list = [program("Sample Player")];
    assert!(everything(&long, &list).len() <= 9);
    assert!(everything(&format!("{long} {long}"), &list).len() <= 9);
}

#[test]
fn three_hundred_programs_make_only_the_nine_results_shown() {
    // The search reads all 300 names, but a result is only made when it is
    // shown: the count of made results is the proof, not a clock.
    let list: Vec<Program> = (0..300)
        .map(|n| program_also(&format!("Program {n:03}"), "tool utility"))
        .collect();
    let (found, made) = find_counted("pro", &list, &[], Scope::Openable, BOTH);
    assert_eq!(found.len(), 9);
    assert_eq!(made, 9);
}

#[test]
fn a_search_over_the_whole_list_still_makes_nine_results() {
    let list: Vec<Program> = (0..300)
        .map(|n| program(&format!("Program {n:03}")))
        .collect();
    let (found, made) = find_counted("program", &list, &[], Scope::Everything, BOTH);
    assert_eq!(found.len(), 9);
    assert_eq!(made, 9);
}

/// Keys in one program are offered only where the keys are known to work, and the
/// mic of one program only where its recordings can be read: four pretended answers.
#[test]
fn the_program_keys_and_mic_follow_their_own_answers() {
    let list = [program("Sample Player")];
    let titles_for = |reach: Reach| {
        let found = find_in("sam", &list, &[], Scope::Everything, reach);
        titles(&found)
            .into_iter()
            .filter(|t| t.contains(" in Sample"))
            .map(str::to_string)
            .collect::<Vec<String>>()
    };
    let mic = "Mute my mic in Sample Player";
    let keys = "Press keys in Sample Player";
    let both = Reach {
        keys: true,
        mic: true,
        levels: NOT_OFFERED,
    };
    assert_eq!(titles_for(both), [mic, keys]);
    assert_eq!(
        titles_for(Reach {
            keys: false,
            mic: true,
            levels: NOT_OFFERED,
        }),
        [mic],
        "no KWin: no keys"
    );
    assert_eq!(
        titles_for(Reach {
            keys: true,
            mic: false,
            levels: NOT_OFFERED,
        }),
        [keys],
        "no recordings: no mic"
    );
    assert!(
        titles_for(Reach::default()).is_empty(),
        "nothing known yet: neither"
    );
}

/// Muting in one program is an option of the mic button, so its words find that button.
#[test]
fn the_words_for_one_program_find_the_mic_button() {
    let found = everything("mute mic one program", &[]);
    assert_eq!(titles(&found), ["Mute my mic"]);
    assert_eq!(form_of(&found[0]).kind, MacroKind::Mic);
    assert_eq!(form_of(&found[0]).of, None);
}

/// The levels are found by their words, where this PC offers them: the PC's volume,
/// a program's volume by the program's name, the mic and the brightness. Nothing
/// this PC does not offer is found.
#[test]
fn the_levels_are_found_by_their_words_where_this_pc_offers_them() {
    let list = [program("Calculator")];
    let offered = Reach {
        keys: false,
        mic: false,
        levels: deck_host::levels::Offers {
            pc: true,
            mic: true,
            program: true,
            light: true,
            keys: false,
            few: false,
        },
    };
    let titles_of = |query: &str, reach: Reach| {
        let found = find_in(query, &list, &[], Scope::Everything, reach);
        found
            .iter()
            .map(|found| found.title.clone())
            .collect::<Vec<String>>()
    };
    let louder = titles_of("louder", offered);
    assert!(
        louder.contains(&"Volume of the PC".to_string()),
        "{louder:?}"
    );
    assert!(
        louder.contains(&"Louder".to_string()),
        "the keys are found too"
    );
    let brighter = titles_of("brighter", offered);
    assert!(
        brighter.contains(&"Brightness of the screen".to_string()),
        "{brighter:?}"
    );
    let calc = titles_of("calc", offered);
    assert!(
        calc.contains(&"Volume of Calculator".to_string()),
        "{calc:?}"
    );
    let mic = titles_of("microphone", offered);
    assert!(mic.contains(&"How loud my mic is".to_string()), "{mic:?}");
    let nothing = titles_of("volume", Reach::default());
    assert!(
        nothing.iter().all(|title| !title.starts_with("Volume of")),
        "nothing is offered until this PC says so: {nothing:?}"
    );
    assert!(
        !titles_of("brighter", Reach::default()).contains(&"Brightness of the screen".to_string())
    );
}

/// The Music tile is found by its words, and "Music on your deck" makes it.
#[test]
fn the_music_tile_is_found_by_typing_music_song_cover_or_player() {
    for query in ["music", "song", "cover", "player"] {
        let found = everything(query, &[]);
        assert!(
            titles(&found).contains(&"Music on your deck"),
            "{query}: {:?}",
            titles(&found)
        );
        let music = found
            .iter()
            .find(|one| one.title == "Music on your deck")
            .expect("found");
        assert_eq!(form_of(music).kind, MacroKind::Music);
    }
}

/// AI limits is found by its words, and leads to "Which one?" for the provider.
#[test]
fn ai_limits_is_found_by_typing_limit_usage_claude_or_tokens() {
    for query in ["limit", "usage", "claude", "tokens"] {
        let found = everything(query, &[]);
        let limits = found
            .iter()
            .find(|one| one.title == "AI limits")
            .unwrap_or_else(|| panic!("{query}: {:?}", titles(&found)));
        assert_eq!(page_of(limits), &Page::Limits, "{query}");
    }
}

/// The AI limits line names no provider: it leads to three.
#[test]
fn the_ai_limits_line_names_no_provider() {
    let found = everything("limit", &[]);
    let limits = found
        .iter()
        .find(|one| one.title == "AI limits")
        .expect("found");
    assert_eq!(limits.line, "How much of your limit is used");
}
