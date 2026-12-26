//! The one-time code is found in `gh`'s words; the sign-in with a fake `gh` in a temp folder
//! gives the code, takes the Enter, and ends when the tool ends or when it is cancelled.

use super::find_code;
#[cfg(unix)]
use super::{Outcome, run};

#[test]
fn the_code_is_found_in_the_words_of_the_tool() {
    assert_eq!(
        find_code("! First copy your one-time code: ABCD-1234").as_deref(),
        Some("ABCD-1234")
    );
    assert_eq!(find_code("(ABCD-1234)").as_deref(), Some("ABCD-1234"));
    assert_eq!(
        find_code("Press Enter to open github.com in your browser..."),
        None
    );
    assert_eq!(
        find_code("abcd-1234"),
        None,
        "a code is capitals and digits"
    );
}

#[cfg(unix)]
fn fake(dir: &std::path::Path, body: &str) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join("gh");
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("written");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("mode");
    path
}

#[cfg(unix)]
#[tokio::test]
async fn the_code_is_given_once_and_a_finished_tool_is_a_done_sign_in() {
    let dir = tempfile::tempdir().expect("temp dir");
    // Reads the Enter from its input before it ends, as the real tool waits for it.
    let gh = fake(
        dir.path(),
        "echo '! First copy your one-time code: WXYZ-9876' >&2\nread line\nexit 0",
    );
    let (_keep, cancel) = tokio::sync::oneshot::channel::<()>();
    let mut codes = Vec::new();
    let outcome = run(&gh, cancel, |code| codes.push(code)).await;
    assert_eq!(outcome, Outcome::Done);
    assert_eq!(codes, ["WXYZ-9876"]);
}

#[cfg(unix)]
#[tokio::test]
async fn a_cancelled_sign_in_is_killed_at_once() {
    let dir = tempfile::tempdir().expect("temp dir");
    let gh = fake(dir.path(), "echo 'ABCD-1234'\nsleep 30");
    let (cancel_tx, cancel) = tokio::sync::oneshot::channel::<()>();
    let started = std::time::Instant::now();
    let task = tokio::spawn(async move { run(&gh, cancel, |_| {}).await });
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let _ = cancel_tx.send(());
    assert_eq!(task.await.expect("joined"), Outcome::Cancelled);
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
}

#[cfg(unix)]
#[tokio::test]
async fn a_tool_that_fails_is_a_failed_sign_in() {
    let dir = tempfile::tempdir().expect("temp dir");
    let gh = fake(dir.path(), "exit 1");
    let (_keep, cancel) = tokio::sync::oneshot::channel::<()>();
    assert_eq!(run(&gh, cancel, |_| {}).await, Outcome::Failed);
}
