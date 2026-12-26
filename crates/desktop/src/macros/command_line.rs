//! A command button's program and its arguments in one line, such as
//! `konsole -e opencode` or `"C:\Program Files\App\app.exe" --new`. Quotes (double
//! or single) group words; a backslash is an ordinary sign, so Windows paths
//! need no escaping. A quote inside a quoted word is doubled. Never a shell:
//! the words are the argument list as they are.

use std::ffi::OsStr;
use std::path::Path;

/// The words of `line`. Err when a quote is not closed.
pub fn split_line(line: &str) -> Result<Vec<String>, &'static str> {
    let mut words = Vec::new();
    // Some while a word is being read; an empty quoted word is a word too.
    let mut word: Option<String> = None;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => words.extend(word.take()),
            '"' | '\'' => {
                let current = word.get_or_insert_with(String::new);
                loop {
                    match chars.next() {
                        None => return Err("A quote is not closed"),
                        Some(inner) if inner == c => {
                            if chars.peek() == Some(&c) {
                                chars.next();
                                current.push(c);
                            } else {
                                break;
                            }
                        }
                        Some(inner) => current.push(inner),
                    }
                }
            }
            other => word.get_or_insert_with(String::new).push(other),
        }
    }
    words.extend(word);
    Ok(words)
}

/// The line that reads back as `program` and `args`. Words with spaces, quotes or
/// nothing in them are quoted.
pub fn join_line(program: &str, args: &[String]) -> String {
    std::iter::once(program)
        .chain(args.iter().map(String::as_str))
        .map(quote_word)
        .collect::<Vec<_>>()
        .join(" ")
}

fn quote_word(word: &str) -> String {
    let plain = !word.is_empty()
        && !word
            .chars()
            .any(|c| c.is_whitespace() || c == '"' || c == '\'');
    if plain {
        word.to_string()
    } else {
        format!("\"{}\"", word.replace('"', "\"\""))
    }
}

/// True when `program` is an executable the window can find: a path that is a
/// file, or a name on the search path (`PATH`). On Windows `.exe`, `.cmd` and
/// `.bat` are tried too.
pub fn program_found_in(program: &str, search_path: Option<&OsStr>) -> bool {
    if program.is_empty() {
        return false;
    }
    let names = program_names(program);
    if program.contains(['/', '\\']) || Path::new(program).is_absolute() {
        return names.iter().any(|name| is_program_file(Path::new(name)));
    }
    let Some(dirs) = search_path else {
        return false;
    };
    std::env::split_paths(dirs).any(|dir| names.iter().any(|name| is_program_file(&dir.join(name))))
}

fn program_names(program: &str) -> Vec<String> {
    let mut names = vec![program.to_string()];
    if cfg!(windows) {
        names.extend([".exe", ".cmd", ".bat"].map(|ext| format!("{program}{ext}")));
    }
    names
}

fn is_program_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    meta.is_file() && has_run_bit(&meta)
}

#[cfg(unix)]
fn has_run_bit(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn has_run_bit(_meta: &std::fs::Metadata) -> bool {
    true
}

/// `line` for storing: when its program is not found as typed but its small-letter
/// name is (`Firefox` on Linux), the small-letter name is stored. Anything else is
/// returned as typed.
pub fn stored_line(line: &str) -> String {
    stored_line_in(line, std::env::var_os("PATH").as_deref())
}

/// `stored_line` with the search path given.
pub fn stored_line_in(line: &str, search_path: Option<&OsStr>) -> String {
    let Ok(words) = split_line(line) else {
        return line.to_string();
    };
    let Some((program, args)) = words.split_first() else {
        return line.to_string();
    };
    let small = program.to_lowercase();
    if small == *program
        || program_found_in(program, search_path)
        || !program_found_in(&small, search_path)
    {
        return line.to_string();
    }
    join_line(&small, args)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        split_line(line).expect("valid line")
    }

    #[test]
    fn words_are_split_on_spaces_and_tabs() {
        assert_eq!(words("konsole -e opencode"), ["konsole", "-e", "opencode"]);
        assert_eq!(words("  a \t b  "), ["a", "b"]);
        assert!(words("   ").is_empty());
    }

    #[test]
    fn double_and_single_quotes_group_words_and_keep_their_spaces() {
        assert_eq!(
            words(r#""C:\Program Files\App\app.exe" --new"#),
            [r"C:\Program Files\App\app.exe", "--new"]
        );
        assert_eq!(words("'my file.txt' x"), ["my file.txt", "x"]);
        assert_eq!(words(r#"a"b c"d"#), ["ab cd"]);
    }

    #[test]
    fn empty_quotes_are_an_empty_word() {
        assert_eq!(words(r#"tool "" x"#), ["tool", "", "x"]);
        assert_eq!(words("tool '' ''"), ["tool", "", ""]);
    }

    #[test]
    fn a_doubled_quote_inside_a_quoted_word_is_one_quote() {
        assert_eq!(words("\"say \"\"hi\"\"\""), ["say \"hi\""]);
        assert_eq!(words("'it''s'"), ["it's"]);
        assert_eq!(words("\"\"\"\""), ["\""]);
    }

    #[test]
    fn a_backslash_is_an_ordinary_sign() {
        assert_eq!(words(r"C:\dir\"), [r"C:\dir\"]);
        assert_eq!(words(r#""C:\my dir\" --x"#), [r"C:\my dir\", "--x"]);
    }

    #[test]
    fn an_open_quote_is_refused() {
        assert!(split_line(r#"tool "open"#).is_err());
        assert!(split_line("tool 'open").is_err());
        assert!(split_line("tool \"a\"\"").is_err());
    }

    #[test]
    fn join_quotes_only_the_words_that_need_it() {
        assert_eq!(
            join_line("konsole", &["-e".into(), "opencode".into()]),
            "konsole -e opencode"
        );
        assert_eq!(
            join_line(r"C:\Program Files\App\app.exe", &["--new".into()]),
            r#""C:\Program Files\App\app.exe" --new"#
        );
        assert_eq!(join_line("tool", &["".into()]), r#"tool """#);
        assert_eq!(
            join_line("tool", &[r#"say "hi""#.into()]),
            r#"tool "say ""hi""""#
        );
        assert_eq!(join_line("tool", &[r"C:\dir\".into()]), r"tool C:\dir\");
    }

    /// Words that have caused trouble in other splitters.
    const NASTY: [&str; 16] = [
        "a b",
        "",
        " ",
        "\\",
        "a\\",
        "x\"y",
        "it's",
        "\"",
        "'",
        "\"'",
        " lead",
        "trail ",
        "tab\there",
        "a\"\"b",
        "''",
        "▶ ▸",
    ];

    #[test]
    fn every_joined_line_reads_back_to_the_same_program_and_arguments() {
        for program in NASTY {
            if program.is_empty() {
                continue;
            }
            for first in NASTY {
                let args: Vec<String> = vec![first.into(), "--plain".into(), String::new()];
                let line = join_line(program, &args);
                let mut expected = vec![program.to_string()];
                expected.extend(args);
                assert_eq!(words(&line), expected, "line {line:?}");
            }
        }
    }

    /// A fixed pseudo-random run over odd characters, so the property holds beyond the cases above.
    #[test]
    fn random_lines_of_odd_characters_read_back_unchanged() {
        const ALPHABET: [char; 10] = ['a', 'Z', ' ', '\t', '"', '\'', '\\', '-', 'é', '▶'];
        let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next = |bound: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % bound as u64) as usize
        };
        let word = |next: &mut dyn FnMut(usize) -> usize, max: usize| -> String {
            (0..next(max + 1))
                .map(|_| ALPHABET[next(ALPHABET.len())])
                .collect()
        };
        for _ in 0..3000 {
            let program = loop {
                let candidate = word(&mut next, 6);
                if !candidate.is_empty() {
                    break candidate;
                }
            };
            let args: Vec<String> = (0..next(4)).map(|_| word(&mut next, 6)).collect();
            let line = join_line(&program, &args);
            let mut expected = vec![program.clone()];
            expected.extend(args);
            assert_eq!(words(&line), expected, "line {line:?}");
        }
    }

    #[test]
    fn a_program_is_found_by_path_or_on_the_search_path() {
        let dir = tempfile::tempdir().expect("temp dir");
        let tool = dir.path().join("firefox");
        std::fs::write(&tool, b"#!/bin/sh\n").expect("write tool");
        make_executable(&tool);
        let search = Some(dir.path().as_os_str());
        assert!(program_found_in("firefox", search));
        assert!(program_found_in(tool.to_str().expect("utf8 path"), None));
        assert!(!program_found_in("missing-tool", search));
        assert!(!program_found_in("firefox", None));
        assert!(!program_found_in("", search));
    }

    fn make_executable(path: &std::path::Path) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("mode");
        }
        #[cfg(not(unix))]
        let _ = path;
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_is_not_executable_is_not_a_program() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("temp dir");
        let tool = dir.path().join("notes");
        std::fs::write(&tool, b"text").expect("write");
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o644)).expect("mode");
        assert!(!program_found_in("notes", Some(dir.path().as_os_str())));
    }

    #[cfg(unix)]
    #[test]
    fn a_program_typed_with_capitals_is_stored_in_small_letters_when_only_that_is_found() {
        let dir = tempfile::tempdir().expect("temp dir");
        let tool = dir.path().join("firefox");
        std::fs::write(&tool, b"#!/bin/sh\n").expect("write tool");
        make_executable(&tool);
        let search = Some(dir.path().as_os_str());
        assert_eq!(stored_line_in("Firefox --new", search), "firefox --new");
        assert_eq!(stored_line_in("firefox", search), "firefox");
        assert_eq!(stored_line_in("Nope", search), "Nope");
    }
}
