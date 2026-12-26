//! Sign-in through `gh auth login --web`: the one-time code `gh` prints is handed to the
//! window, the Enter that `gh` waits for is sent for the person, and the sign-in ends by
//! itself when the tool ends, after 15 minutes, or when it is cancelled (killed). `gh` is
//! not asked to open a browser: its `BROWSER` does nothing (see `cli::apply_env`).

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::{mpsc, oneshot};

use super::cli;

/// The longest a sign-in may wait for the person.
pub const LIMIT: Duration = Duration::from_secs(15 * 60);
/// The most text of `gh`'s output that is read at all.
const READ_LIMIT: usize = 64 * 1024;

/// How the sign-in ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Done,
    Cancelled,
    TimedOut,
    Failed,
}

/// The one-time code in a line of `gh`'s output: four and four characters, capitals and digits.
pub fn find_code(line: &str) -> Option<String> {
    line.split_whitespace().find_map(|word| {
        let word = word.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-');
        let bytes = word.as_bytes();
        let shaped = bytes.len() == 9
            && bytes[4] == b'-'
            && bytes
                .iter()
                .enumerate()
                .all(|(index, b)| index == 4 || b.is_ascii_uppercase() || b.is_ascii_digit());
        shaped.then(|| word.to_string())
    })
}

/// Runs the sign-in. `on_code` is called once with the code; `cancel` ends it at once.
pub async fn run(
    program: &Path,
    cancel: oneshot::Receiver<()>,
    mut on_code: impl FnMut(String),
) -> Outcome {
    let mut command = Command::new(program);
    command
        .args([
            "auth",
            "login",
            "--hostname",
            "github.com",
            "--git-protocol",
            "https",
            "--web",
            "--skip-ssh-key",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    cli::apply_env(&mut command, false);
    let Ok(mut child) = command.spawn() else {
        return Outcome::Failed;
    };
    let (Some(mut stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        return Outcome::Failed;
    };
    let (lines_tx, mut lines) = mpsc::unbounded_channel::<String>();
    tokio::spawn(read_lines(BufReader::new(stdout), lines_tx.clone()));
    tokio::spawn(read_lines(BufReader::new(stderr), lines_tx.clone()));
    drop(lines_tx);

    let finished = async {
        let mut code_seen = false;
        while let Some(line) = lines.recv().await {
            if !code_seen && let Some(code) = find_code(&line) {
                code_seen = true;
                on_code(code);
                // The Enter that `gh` waits for, for the person.
                let _ = stdin.write_all(b"\n").await;
            }
        }
        match child.wait().await {
            Ok(status) if status.success() => Outcome::Done,
            _ => Outcome::Failed,
        }
    };
    tokio::select! {
        result = tokio::time::timeout(LIMIT, finished) => result.unwrap_or(Outcome::TimedOut),
        _ = cancel => Outcome::Cancelled,
    }
}

/// Sends each line of a reader until it ends or the text read is over the limit.
async fn read_lines<R: tokio::io::AsyncRead + Unpin>(
    reader: BufReader<R>,
    sender: mpsc::UnboundedSender<String>,
) {
    let mut lines = reader.lines();
    let mut read = 0usize;
    while let Ok(Some(line)) = lines.next_line().await {
        read += line.len();
        if read > READ_LIMIT || sender.send(line).is_err() {
            break;
        }
    }
}

#[cfg(test)]
#[path = "signin_tests.rs"]
mod tests;
