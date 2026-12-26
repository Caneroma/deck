//! GitHub through its own tool `gh`, which keeps the sign-in: DrawerDeck never sees the
//! token. It asks one GraphQL question and the notifications every 3 minutes, and only
//! while the GitHub connection is on and a device in its list watches the alerts. It only
//! reads. The pieces: `cli` runs `gh`, `parse` reads its answers, `state` says where it
//! stands, `source` turns a reading into alerts, `signin` runs the sign-in.

pub mod cli;
pub mod parse;
pub mod signin;
pub mod source;
pub mod state;

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tokio::sync::oneshot;

use self::signin::Outcome;
use self::source::{GithubAlerts, Input, Reading, Settings};
use self::state::{Problem, Status, problem_of, sentence};
use crate::alerts::Source;
use crate::alerts::service::AlertService;
use crate::connections::{Connection, GITHUB};

/// The tool `gh` as a program: where it is.
pub type Program = PathBuf;

/// How long after a look the next one is made, while the connection is in use.
pub const LOOK_EVERY: Duration = Duration::from_secs(3 * 60);
/// How often the loop checks whether a look is due.
const TICK: Duration = Duration::from_secs(10);

/// The one question: my reviews, my open pull requests with their checks.
pub const QUERY: &str = "query { \
  reviews: search(query: \"is:open is:pr review-requested:@me archived:false\", type: ISSUE, first: 30) { \
    nodes { ... on PullRequest { number title repository { nameWithOwner } } } } \
  mine: search(query: \"is:open is:pr author:@me archived:false\", type: ISSUE, first: 30) { \
    nodes { ... on PullRequest { number title repository { nameWithOwner } \
      commits(last: 1) { nodes { commit { statusCheckRollup { state } } } } } } } }";

/// GitHub as the alerts and the window see it.
pub struct Github {
    status: Mutex<Status>,
    /// The tool to run; None finds `gh` on the PATH each time.
    program: Option<PathBuf>,
    source: Mutex<GithubAlerts>,
    last_look: Mutex<Option<Instant>>,
    sign_in: Mutex<Option<oneshot::Sender<()>>>,
    runtime: tokio::runtime::Handle,
    /// Counts the looks made, for the tests.
    looks: AtomicU64,
}

impl Github {
    /// Needs a running tokio runtime: the sign-in runs on it.
    pub fn new(program: Option<PathBuf>) -> Self {
        Self {
            status: Mutex::new(Status::Unknown),
            program,
            source: Mutex::new(GithubAlerts::default()),
            last_look: Mutex::new(None),
            sign_in: Mutex::new(None),
            runtime: tokio::runtime::Handle::current(),
            looks: AtomicU64::new(0),
        }
    }

    pub fn status(&self) -> Status {
        lock(&self.status).clone()
    }

    /// The sentence the window shows for the state now.
    pub fn sentence(&self) -> String {
        sentence(&self.status())
    }

    /// How many looks were made.
    pub fn looks(&self) -> u64 {
        self.looks.load(Ordering::SeqCst)
    }

    fn program(&self) -> Option<PathBuf> {
        self.program.clone().or_else(cli::find)
    }

    fn set_status(&self, status: Status) {
        *lock(&self.status) = status;
    }

    /// Nothing is watched: the next time it is, the alerts are looked at as if new.
    fn idle(&self) {
        *lock(&self.source) = GithubAlerts::default();
        *lock(&self.last_look) = None;
    }

    /// Looks now: one question and the notifications, then the alerts that changed.
    pub async fn look(&self, alerts: &AlertService, settings: Settings) {
        self.looks.fetch_add(1, Ordering::SeqCst);
        *lock(&self.last_look) = Some(Instant::now());
        let Some(program) = self.program().filter(|path| path.is_file()) else {
            self.set_status(Status::NoGh);
            return;
        };
        match fetch(&program).await {
            Ok((login, reading)) => {
                self.set_status(Status::SignedIn(login));
                let input = Input { reading, settings };
                let changes = lock(&self.source).look(&input, unix_ms());
                alerts.apply(changes);
            }
            // The last alerts stay; the window says what to do.
            Err(problem) => self.set_status(problem.into()),
        }
    }

    /// Starts the sign-in with `gh auth login`. Refused while `gh` is missing or a sign-in
    /// is under way.
    pub fn start_sign_in(self: &Arc<Self>) -> Result<(), &'static str> {
        let Some(program) = self.program().filter(|path| path.is_file()) else {
            return Err(NO_GH_LINE);
        };
        let (cancel, cancelled) = oneshot::channel();
        {
            let mut slot = lock(&self.sign_in);
            if slot.is_some() {
                return Err("Sign-in is already under way.");
            }
            *slot = Some(cancel);
        }
        self.set_status(Status::SigningIn(String::new()));
        let me = Arc::clone(self);
        self.runtime.spawn(async move {
            let outcome = signin::run(&program, cancelled, |code| {
                me.set_status(Status::SigningIn(code));
            })
            .await;
            *lock(&me.sign_in) = None;
            let status = match outcome {
                Outcome::Done => match signed_in(&program).await {
                    Ok(login) => Status::SignedIn(login),
                    Err(problem) => problem.into(),
                },
                Outcome::Cancelled => Status::NotSignedIn,
                Outcome::TimedOut | Outcome::Failed => Status::Failed,
            };
            me.set_status(status);
        });
        Ok(())
    }

    /// Ends a sign-in under way: the tool is killed.
    pub fn cancel_sign_in(&self) {
        if let Some(cancel) = lock(&self.sign_in).take() {
            let _ = cancel.send(());
        }
    }
}

/// The line the window shows when `gh` is missing.
pub const NO_GH_LINE: &str =
    "The tool gh is not on this PC. Install it from cli.github.com, then press Sign in.";

/// The loop that looks while the GitHub connection is on and a device in its list watches.
pub async fn run(alerts: AlertService, github: Arc<Github>) {
    let mut tick = tokio::time::interval(TICK);
    loop {
        tick.tick().await;
        let connection = alerts.connections().get(GITHUB);
        if !in_use(&alerts, &connection) {
            github.idle();
            continue;
        }
        let due = lock(&github.last_look).is_none_or(|at| at.elapsed() >= LOOK_EVERY);
        if due {
            github.look(&alerts, settings_of(&connection)).await;
        }
    }
}

/// Whether the connection is on and a device in its list watches the alerts now.
pub fn in_use(alerts: &AlertService, connection: &Connection) -> bool {
    let watching = alerts.watching_devices();
    connection.on
        && connection
            .devices
            .iter()
            .any(|device| watching.contains(device))
}

/// The choices and the projects of the connection, as the source reads them.
pub fn settings_of(connection: &Connection) -> Settings {
    Settings {
        projects: connection.projects.clone(),
        review: connection.choice("review"),
        build_failed: connection.choice("build_failed"),
        mention: connection.choice("mention"),
    }
}

/// One look at GitHub: who is signed in, the question, and the notifications.
async fn fetch(program: &std::path::Path) -> Result<(String, Reading), Problem> {
    let login = signed_in(program).await?;
    let query = format!("query={QUERY}");
    let text = cli::run(program, &["api", "graphql", "-f", &query])
        .await
        .map_err(|error| problem_of(&error))?;
    let graph = parse::parse_graphql(&text).map_err(|_| Problem::Failed)?;
    let text = cli::run(program, &["api", "notifications"])
        .await
        .map_err(|error| problem_of(&error))?;
    let mentions = parse::parse_mentions(&text).map_err(|_| Problem::Failed)?;
    Ok((login, Reading { graph, mentions }))
}

/// The login of the signed-in account. An older `gh` without the status as JSON is asked
/// for the login of its user.
async fn signed_in(program: &std::path::Path) -> Result<String, Problem> {
    match cli::run(program, &["auth", "status", "--json", "hosts"]).await {
        Ok(text) => parse::parse_login(&text).ok_or(Problem::NotSignedIn),
        Err(cli::CliError::Exit { stderr, .. }) if stderr.contains("unknown flag") => {
            let text = cli::run(program, &["api", "user", "--jq", ".login"])
                .await
                .map_err(|error| problem_of(&error))?;
            parse::parse_user_login(&text).ok_or(Problem::NotSignedIn)
        }
        Err(error) => Err(problem_of(&error)),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis().min(u64::MAX as u128) as u64)
        .unwrap_or(0)
}
