//! GitHub's state as the window reads it: one short sentence for each state, saying what to
//! do. What `gh` printed is only sorted into a problem; it is never shown or logged.

use super::cli::CliError;

/// The line under the GitHub switch: the tool only reads.
pub const SIGN_OUT_LINE: &str = "DrawerDeck only reads. To sign out, run gh auth logout.";

/// Where GitHub stands for the alerts and the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Not looked at yet.
    Unknown,
    /// The tool `gh` is not on this PC.
    NoGh,
    /// `gh` has no signed-in account.
    NotSignedIn,
    /// Signed in as this login.
    SignedIn(String),
    /// Sign-in is under way: the code to type, empty while it is not known yet.
    SigningIn(String),
    /// GitHub asks for a pause.
    TooOften,
    /// No internet on this PC.
    NoInternet,
    /// Something else went wrong.
    Failed,
}

/// What went wrong with a call to `gh`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    NoGh,
    NotSignedIn,
    TooOften,
    NoInternet,
    Failed,
}

impl From<Problem> for Status {
    fn from(problem: Problem) -> Self {
        match problem {
            Problem::NoGh => Self::NoGh,
            Problem::NotSignedIn => Self::NotSignedIn,
            Problem::TooOften => Self::TooOften,
            Problem::NoInternet => Self::NoInternet,
            Problem::Failed => Self::Failed,
        }
    }
}

/// The problem of a call that failed. Only the text of an exit is looked at, and only for
/// the words it contains.
pub fn problem_of(error: &CliError) -> Problem {
    match error {
        CliError::NotInstalled => Problem::NoGh,
        CliError::Exit { stderr, .. } => classify(stderr),
        CliError::Spawn | CliError::TimedOut | CliError::TooLarge => Problem::Failed,
    }
}

/// Sorts a text `gh` printed into its problem.
pub fn classify(text: &str) -> Problem {
    let text = text.to_ascii_lowercase();
    if text.contains("rate limit") {
        Problem::TooOften
    } else if [
        "no such host",
        "dial tcp",
        "could not resolve",
        "network is unreachable",
        "no route to host",
        "i/o timeout",
        "connection refused",
    ]
    .iter()
    .any(|word| text.contains(word))
    {
        Problem::NoInternet
    } else if text.contains("not logged in")
        || text.contains("not logged into")
        || text.contains("gh auth login")
    {
        Problem::NotSignedIn
    } else {
        Problem::Failed
    }
}

/// The sentence the window shows for a state.
pub fn sentence(status: &Status) -> String {
    match status {
        Status::Unknown => {
            "Not looked at yet. It looks while a device in the list watches.".to_string()
        }
        Status::NoGh => {
            "The tool gh is not on this PC. Install it from cli.github.com, then press Sign in."
                .to_string()
        }
        Status::NotSignedIn => {
            "Not signed in. Press Sign in to read your reviews and builds.".to_string()
        }
        Status::SignedIn(login) => format!("Signed in as {login}."),
        Status::SigningIn(code) if code.is_empty() => {
            "Signing in. The code comes in a moment.".to_string()
        }
        Status::SigningIn(code) => {
            format!("Type the code {code} at https://github.com/login/device. Cancel stops it.")
        }
        Status::TooOften => {
            "GitHub asks for a pause. DrawerDeck tries again in a few minutes.".to_string()
        }
        Status::NoInternet => "No internet on this PC. The alerts stay as they were.".to_string(),
        Status::Failed => {
            "GitHub did not answer. DrawerDeck tries again in a few minutes.".to_string()
        }
    }
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
