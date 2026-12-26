use super::*;
use crate::macros::picture::PICTURES;
use deck_host::macros::{Switch, When};

fn program(name: &str, command: &str, args: &[&str], categories: &[&str]) -> Program {
    Program {
        name: name.into(),
        command: command.into(),
        args: args.iter().map(|a| a.to_string()).collect(),
        categories: categories.iter().map(|c| c.to_string()).collect(),
        ..Program::default()
    }
}

/// A button as an older version made it: "New button", a star, slate.
fn old_new_button() -> MacroForm {
    crate::buttons::edit_save::new_form("Buttons")
}

fn looks(form: &MacroForm) -> (&str, &str, &str) {
    (&form.label, &form.icon, &form.colour)
}

fn to(form: &mut MacroForm, choice: Choice) {
    let from = filled(of_form(form), form, None);
    change(form, &from, choice);
}

#[test]
fn every_choice_has_a_picture_the_phone_draws_and_one_of_the_seven_colours() {
    for info in &CHOICES {
        assert!(PICTURES.contains(&info.picture), "{:?}", info.choice);
        assert!(SWATCHES.contains(&info.colour), "{:?}", info.choice);
    }
}

#[test]
fn a_stored_button_is_the_choice_its_fields_make() {
    let form = |kind, chord: &[&str], program: &str| MacroForm {
        kind,
        chord: chord.iter().map(|k| k.to_string()).collect(),
        program: program.into(),
        ..MacroForm::default()
    };
    let cases = [
        (form(MacroKind::Url, &[], ""), Choice::Website),
        (form(MacroKind::Script, &[], ""), Choice::Script),
        (
            form(MacroKind::Hotkey, &["print_screen"], ""),
            Choice::Screenshot,
        ),
        (
            form(MacroKind::Hotkey, &["play_pause"], ""),
            Choice::PlayPause,
        ),
        (form(MacroKind::Hotkey, &["next_track"], ""), Choice::Next),
        (
            form(MacroKind::Hotkey, &["prev_track"], ""),
            Choice::Previous,
        ),
        (form(MacroKind::Hotkey, &["volume_up"], ""), Choice::Volume),
        (
            form(MacroKind::Hotkey, &["volume_down"], ""),
            Choice::Volume,
        ),
        (form(MacroKind::Hotkey, &["mute"], ""), Choice::Keys),
        (
            form(MacroKind::Hotkey, &["ctrl", "play_pause"], ""),
            Choice::Keys,
        ),
        (form(MacroKind::Hotkey, &[], ""), Choice::Keys),
        (form(MacroKind::Command, &[], "firefox"), Choice::Program),
        (form(MacroKind::Command, &[], ""), Choice::Program),
    ];
    for (form, choice) in cases {
        assert_eq!(
            of_form(&form),
            choice,
            "{:?} {:?}",
            form.chord,
            form.program
        );
    }
    let opened = join_line(OPENER, &["/home/u/My Files".to_string()]);
    assert_eq!(
        of_form(&form(MacroKind::Command, &[], &opened)),
        Choice::Folder
    );
    assert_eq!(
        folder_path(&form(MacroKind::Command, &[], &opened)).as_deref(),
        Some("/home/u/My Files")
    );
    // A web address opened by hand, or with more behind it, stays a program.
    for line in [
        format!("{OPENER} https://example.invalid"),
        format!("{OPENER} /a /b"),
        OPENER.to_string(),
    ] {
        assert_eq!(
            of_form(&form(MacroKind::Command, &[], &line)),
            Choice::Program
        );
    }
}

#[test]
fn a_choice_fills_in_name_picture_and_colour() {
    let mut form = old_new_button();
    to(&mut form, Choice::Website);
    assert_eq!(form.kind, MacroKind::Url);
    assert_eq!(looks(&form), ("Website", ":globe", BLUE));
    to(&mut form, Choice::PlayPause);
    assert_eq!(form.chord, ["play_pause"]);
    assert_eq!(looks(&form), ("Play and pause", ":play", CYAN));
    to(&mut form, Choice::Screenshot);
    assert_eq!(form.chord, ["print_screen"]);
    assert_eq!(looks(&form), ("Screenshot", ":image", SLATE));
    to(&mut form, Choice::Keys);
    assert!(form.chord.is_empty(), "no key yet");
    assert_eq!(looks(&form), ("Keys", ":keyboard", BLUE));
    to(&mut form, Choice::Script);
    assert_eq!(looks(&form), ("Script", ":file-code", SLATE));
    to(&mut form, Choice::Volume);
    assert_eq!(form.chord, ["volume_up"]);
    assert_eq!(looks(&form), ("Louder", ":speaker-high", CYAN));
    to(&mut form, Choice::Folder);
    assert_eq!(form.program, "");
    assert_eq!(looks(&form), ("Folder", ":folder", AMBER));
}

#[test]
fn what_the_person_has_set_stays_when_the_choice_changes() {
    let mut form = old_new_button();
    to(&mut form, Choice::Website);
    form.label = "My site".into();
    form.colour = SWATCHES[0].into();
    to(&mut form, Choice::Next);
    assert_eq!(looks(&form), ("My site", ":skip-forward", SWATCHES[0]));
    form.icon = ":heart".into();
    to(&mut form, Choice::Previous);
    assert_eq!(looks(&form), ("My site", ":heart", SWATCHES[0]));

    // An old picture or symbol, and a colour that is none of ours, are the person's.
    let mut old = MacroForm {
        label: "Browser".into(),
        icon: "▣".into(),
        colour: "#123456".into(),
        program: "firefox".into(),
        ..MacroForm::default()
    };
    to(&mut old, Choice::Website);
    assert_eq!(looks(&old), ("Browser", "▣", "#123456"));
    // Slate chosen for a button that has its own picture stays too.
    let mut slate = old_new_button();
    to(&mut slate, Choice::Website);
    slate.colour = SLATE.into();
    to(&mut slate, Choice::Next);
    assert_eq!(slate.colour, SLATE);
}

#[test]
fn keys_that_were_recorded_stay_when_press_keys_is_chosen_again() {
    let mut form = MacroForm {
        kind: MacroKind::Hotkey,
        chord: vec!["ctrl".into(), "c".into()],
        ..old_new_button()
    };
    to(&mut form, Choice::Keys);
    assert_eq!(form.chord, ["ctrl", "c"]);
}

#[test]
fn louder_and_quieter_carry_their_own_name_and_picture() {
    let mut form = old_new_button();
    to(&mut form, Choice::Volume);
    let from = filled(Choice::Volume, &form, None);
    set_louder(&mut form, &from, false);
    assert_eq!(form.chord, ["volume_down"]);
    assert_eq!(looks(&form), ("Quieter", ":speaker-low", CYAN));
    form.label = "Softer".into();
    let from = filled(Choice::Volume, &form, None);
    set_louder(&mut form, &from, true);
    assert_eq!(looks(&form), ("Softer", ":speaker-high", CYAN));
}

#[test]
fn taking_a_program_fills_in_its_name_and_a_picture_that_fits_it() {
    let player = program(
        "Music player",
        "player",
        &["--new"],
        &["AudioVideo", "Audio"],
    );
    let mut form = old_new_button();
    to(&mut form, Choice::Program);
    assert_eq!(looks(&form), ("Program", ":app-window", CYAN));
    form.env.insert("A".into(), "1".into());
    let from = filled(Choice::Program, &form, None);
    take_program(&mut form, &from, &player);
    assert_eq!(form.program, "player --new");
    assert!(form.env.is_empty() && form.cwd.is_none());
    assert_eq!(looks(&form), ("Music player", ":music-notes", CYAN));

    let browser = Program {
        cwd: Some("/opt/b".into()),
        ..program("Browser", "/opt/b/run it", &[], &["Network", "WebBrowser"])
    };
    let from = filled(Choice::Program, &form, Some(&player));
    take_program(&mut form, &from, &browser);
    assert_eq!(form.program, "\"/opt/b/run it\"");
    assert_eq!(form.cwd.as_deref(), Some("/opt/b"));
    assert_eq!(looks(&form), ("Browser", ":globe", CYAN));

    form.label = "Surf".into();
    let from = filled(Choice::Program, &form, Some(&browser));
    take_program(&mut form, &from, &player);
    assert_eq!(looks(&form), ("Surf", ":music-notes", CYAN));

    let long = program(&"é".repeat(70), "long", &[], &[]);
    let mut form = old_new_button();
    let from = filled(Choice::Program, &form, None);
    take_program(&mut form, &from, &long);
    assert_eq!(form.label.chars().count(), 48);
}

#[test]
fn each_known_kind_of_program_has_a_picture_of_ours() {
    for (categories, picture) in [
        (&["Game"][..], "game-controller"),
        (&["System", "TerminalEmulator"], "terminal-window"),
        (&["System", "FileTools", "FileManager"], "folder"),
        (&["Network", "Email"], "envelope-simple"),
        (&["Network", "InstantMessaging"], "chat-circle-dots"),
        (&["AudioVideo", "Player", "Video"], "play"),
        (&["AudioVideo", "Audio", "Recorder"], "record"),
        (&["Development", "IDE"], "code"),
        (&["Utility", "TextEditor"], "note-pencil"),
        (&["Utility", "Calculator"], "calculator"),
        (&["Graphics"], "image"),
        (&["Office"], "article"),
        (&["Utility"], "app-window"),
        (&[], "app-window"),
    ] {
        let found = picture_of(&program("x", "x", &[], categories));
        assert_eq!(found, picture, "{categories:?}");
        assert!(PICTURES.contains(&found));
    }
}

#[test]
fn a_folder_or_file_is_named_after_itself() {
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("Plan 2027.pdf");
    std::fs::write(&file, b"x").expect("write");
    let folder = dir.path().join("Holiday photos");
    std::fs::create_dir(&folder).expect("folder");

    let mut form = old_new_button();
    to(&mut form, Choice::Folder);
    let from = filled(Choice::Folder, &form, None);
    set_path(&mut form, &from, folder.to_str().expect("text"));
    assert_eq!(folder_path(&form).as_deref(), folder.to_str());
    assert_eq!(looks(&form), ("Holiday photos", ":folder", AMBER));
    let from = filled(Choice::Folder, &form, None);
    set_path(&mut form, &from, file.to_str().expect("text"));
    assert_eq!(looks(&form), ("Plan 2027.pdf", ":article", AMBER));
    form.label = "The plan".into();
    let from = filled(Choice::Folder, &form, None);
    set_path(&mut form, &from, "/");
    assert_eq!(looks(&form), ("The plan", ":folder", AMBER));
}

#[test]
fn a_stored_command_is_matched_to_the_program_it_starts() {
    let programs = [
        program("Konsole", "konsole", &[], &[]),
        program("Firefox", "/usr/lib/firefox/firefox", &[], &[]),
        program("Game", "steam", &["steam://rungameid/7"], &[]),
        program("Steam", "steam", &[], &[]),
        program("Shell tool", "sh", &["-c", "tool"], &[]),
    ];
    let matched = |command: &str, args: &[&str]| {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        match_program(&programs, command, &args)
            .map(|(index, own)| (programs[index].name.as_str(), args[own..].to_vec()))
    };
    let none: Vec<String> = Vec::new();
    assert_eq!(matched("konsole", &[]), Some(("Konsole", none.clone())));
    assert_eq!(
        matched("konsole", &["-e", "opencode"]),
        Some(("Konsole", vec!["-e".into(), "opencode".into()]))
    );
    assert_eq!(matched("firefox", &[]), Some(("Firefox", none.clone())));
    assert_eq!(
        matched("/usr/bin/konsole", &["x"]),
        Some(("Konsole", vec!["x".into()]))
    );
    assert_eq!(
        matched("steam", &["steam://rungameid/7"]),
        Some(("Game", none.clone()))
    );
    assert_eq!(matched("steam", &[]), Some(("Steam", none.clone())));
    assert_eq!(matched("sh", &["-c", "tool"]), Some(("Shell tool", none)));
    assert_eq!(matched("sh", &["-c", "other"]), None);
    assert_eq!(matched("sh", &[]), None);
    assert_eq!(matched("unknown", &[]), None);
}

#[test]
fn what_is_opened_with_a_program_reads_back_as_the_same_arguments() {
    for extra in [
        &[][..],
        &["https://example.invalid/a b"],
        &["/home/u/My Files/a.txt"],
        &["--new-window"],
        &["--title=My App"],
        &["-e", "opencode"],
        &["one", "two words"],
    ] {
        let extra: Vec<String> = extra.iter().map(|a| a.to_string()).collect();
        let shown = shown_extra(&extra);
        assert_eq!(typed_extra(&shown).as_ref(), Ok(&extra), "{shown:?}");
    }
    // One thing typed is one argument, spaces and all; options are split.
    assert_eq!(typed_extra(" /a b c "), Ok(vec!["/a b c".to_string()]));
    assert_eq!(
        typed_extra("-e top"),
        Ok(vec!["-e".to_string(), "top".to_string()])
    );
    assert!(typed_extra("\"open").is_err());
    assert_eq!(shown_extra(&["a b".to_string()]), "a b");
}

#[test]
fn mic_and_sound_stand_first_among_the_sound_choices_and_are_finished_buttons_at_once() {
    let listed: Vec<Choice> = CHOICES
        .iter()
        .filter(|info| {
            matches!(
                info.choice,
                Choice::Mic
                    | Choice::Sound
                    | Choice::PlayPause
                    | Choice::Next
                    | Choice::Previous
                    | Choice::Volume
            )
        })
        .map(|info| info.choice)
        .collect();
    assert_eq!(listed[..3], [Choice::Mic, Choice::Sound, Choice::PlayPause]);
    for (choice, kind, name, picture, colour) in [
        (
            Choice::Mic,
            MacroKind::Mic,
            "Mic",
            ":microphone",
            SWATCHES[2],
        ),
        (
            Choice::Sound,
            MacroKind::Sound,
            "Sound",
            ":speaker-high",
            SWATCHES[3],
        ),
    ] {
        let mut form = old_new_button();
        to(&mut form, choice);
        assert_eq!(form.kind, kind);
        assert_eq!(looks(&form), (name, picture, colour));
        assert_eq!(of_form(&form), choice);
        assert!(form.validate(&[]).is_empty(), "{name}");
    }
}

#[test]
fn another_choice_lets_go_of_the_device_and_the_words() {
    let mut form = old_new_button();
    to(&mut form, Choice::Mic);
    form.device = Some("desk".into());
    form.switch = Some(deck_host::macros::Switch {
        on: "Live".into(),
        ..Default::default()
    });
    let mut same = form.clone();
    to(&mut same, Choice::Mic);
    assert_eq!(same, form, "the same choice keeps them");
    for other in [Choice::Sound, Choice::Keys, Choice::Website] {
        let mut changed = form.clone();
        to(&mut changed, other);
        assert_eq!((changed.device, changed.switch), (None, None), "{other:?}");
    }
}

#[test]
fn lock_and_sleep_are_listed_with_the_pc_things_and_are_filled_in_at_once() {
    let listed: Vec<Choice> = CHOICES
        .iter()
        .filter(|info| {
            matches!(
                info.choice,
                Choice::Screenshot | Choice::Lock | Choice::Sleep
            )
        })
        .map(|info| info.choice)
        .collect();
    assert_eq!(listed, [Choice::Screenshot, Choice::Lock, Choice::Sleep]);

    let mut lock = old_new_button();
    to(&mut lock, Choice::Lock);
    assert_eq!(lock.kind, MacroKind::Lock);
    assert_eq!(looks(&lock), ("Lock", ":lock-simple", SWATCHES[6]));
    assert_eq!(of_form(&lock), Choice::Lock);
    assert!(!lock.confirm, "lock is one click: nothing is asked first");
    assert!(lock.validate(&[]).is_empty());

    let mut sleep = old_new_button();
    to(&mut sleep, Choice::Sleep);
    assert_eq!(sleep.kind, MacroKind::Sleep);
    assert_eq!(looks(&sleep), ("Sleep", ":moon", SWATCHES[5]));
    assert_eq!(of_form(&sleep), Choice::Sleep);
    assert!(sleep.confirm, "sleep starts with Ask first on");
    assert!(sleep.validate(&[]).is_empty());

    // Going from sleep to lock turns the asking off again, and back on for sleep.
    to(&mut sleep, Choice::Lock);
    assert!(!sleep.confirm);
    to(&mut sleep, Choice::Sleep);
    assert!(sleep.confirm);
}

#[test]
fn a_button_that_shows_on_and_off_is_still_what_it_presses() {
    let way = Some(Switch {
        when: Some(When::Records {
            program: "tool".into(),
        }),
        ..Switch::default()
    });
    let keys = MacroForm {
        kind: MacroKind::Hotkey,
        chord: vec!["play_pause".into()],
        switch: way.clone(),
        ..MacroForm::default()
    };
    assert_eq!(of_form(&keys), Choice::Keys);
    let program = MacroForm {
        kind: MacroKind::Command,
        program: "tool".into(),
        switch: way.clone(),
        ..MacroForm::default()
    };
    assert_eq!(of_form(&program), Choice::Program);
    let script = MacroForm {
        kind: MacroKind::Script,
        script: "echo".into(),
        switch: way,
        ..MacroForm::default()
    };
    assert_eq!(of_form(&script), Choice::Script);
    let mic = MacroForm {
        kind: MacroKind::Mic,
        switch: Some(Switch {
            on: "Live".into(),
            ..Switch::default()
        }),
        ..MacroForm::default()
    };
    assert_eq!(of_form(&mic), Choice::Mic);
}

#[test]
fn a_stored_one_of_a_few_is_shown_as_one_that_is_not_picked_yet() {
    let definition = deck_host::macros::MacroRegistry::from_toml(
        "[[macros]]\nid = \"outputs\"\nlabel = \"Sound\"\nkind = \"few\"\n\n[macros.few]\noutputs = [{ name = \"a\", label = \"A\" }, { name = \"b\", label = \"B\" }]\n",
    )
    .expect("valid few")
    .macros()[0]
        .clone();
    let form = MacroForm::from_definition(&definition);
    assert_eq!(of_form(&form), Choice::Few);
    assert!(!CHOICES.iter().any(|info| info.choice == Choice::Few));
}

#[test]
fn a_timer_tile_is_the_timer_choice_and_the_choice_makes_a_timer_tile() {
    let mut form = MacroForm {
        kind: MacroKind::Timer,
        ..MacroForm::default()
    };
    assert_eq!(of_form(&form), Choice::Timer);
    assert_eq!(info(Choice::Timer).button, "Timer");
    assert_eq!(info(Choice::Timer).picture, "timer");
    to(&mut form, Choice::Timer);
    assert_eq!(form.kind, MacroKind::Timer);
}
