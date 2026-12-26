//! What GitHub raises on the list, from invented readings: reviews as one alert with a
//! count, a failed build for each pull request, a mention for each unread one, the
//! projects chosen, the first look capped at five, and a settled matter taken away.

use super::{GithubAlerts, Input, Reading, Settings};
use crate::alerts::Source;
use crate::alerts::book::{Change, Right, What};
use crate::connections::GITHUB;
use crate::connections::github::parse::{Checks, Graph, Mention, Pr};

const T0: u64 = 9_000_000;

fn pr(repo: &str, number: u64, checks: Checks) -> Pr {
    Pr {
        repo: repo.to_string(),
        number,
        title: format!("pull {number}"),
        checks,
    }
}

fn all_on() -> Settings {
    Settings {
        projects: Vec::new(),
        review: true,
        build_failed: true,
        mention: true,
    }
}

fn input(reviews: Vec<Pr>, mine: Vec<Pr>, mentions: Vec<Mention>, settings: Settings) -> Input {
    Input {
        reading: Reading {
            graph: Graph { reviews, mine },
            mentions,
        },
        settings,
    }
}

fn raise(key: &str, what: What, name: &str) -> Change {
    Change::Raise {
        key: key.to_string(),
        source: "GitHub".to_string(),
        what,
        name: name.to_string(),
        right: Right::Connection(GITHUB),
    }
}

fn settle(key: &str) -> Change {
    Change::Settle {
        key: key.to_string(),
    }
}

#[test]
fn reviews_are_one_alert_that_waits_and_counts_them_in_its_name() {
    let mut source = GithubAlerts::default();
    let changes = source.look(
        &input(
            vec![
                pr("acme/site", 12, Checks::None),
                pr("acme/site", 13, Checks::None),
            ],
            Vec::new(),
            Vec::new(),
            all_on(),
        ),
        T0,
    );
    assert_eq!(
        changes,
        [raise(
            "github:review",
            What::Waits,
            "2 reviews in acme/site"
        )]
    );
}

#[test]
fn reviews_across_projects_are_counted_without_a_project_name() {
    let mut source = GithubAlerts::default();
    let changes = source.look(
        &input(
            vec![
                pr("acme/site", 1, Checks::None),
                pr("acme/tools", 2, Checks::None),
            ],
            Vec::new(),
            Vec::new(),
            all_on(),
        ),
        T0,
    );
    assert_eq!(changes, [raise("github:review", What::Waits, "2 reviews")]);
}

#[test]
fn a_failed_build_raises_one_alert_for_each_pull_request_and_a_passed_one_settles_it() {
    let mut source = GithubAlerts::default();
    let first = source.look(
        &input(
            Vec::new(),
            vec![
                pr("acme/site", 7, Checks::Failed),
                pr("acme/site", 8, Checks::Passed),
            ],
            Vec::new(),
            all_on(),
        ),
        T0,
    );
    assert_eq!(
        first,
        [raise("github:build:acme/site#7", What::Failed, "acme/site")]
    );
    let later = source.look(
        &input(
            Vec::new(),
            vec![pr("acme/site", 7, Checks::Passed)],
            Vec::new(),
            all_on(),
        ),
        T0 + 180_000,
    );
    assert_eq!(later, [settle("github:build:acme/site#7")]);
}

#[test]
fn a_pull_request_that_is_gone_settles_its_build_and_the_review_when_none_is_left() {
    let mut source = GithubAlerts::default();
    source.look(
        &input(
            vec![pr("acme/site", 12, Checks::None)],
            vec![pr("acme/site", 7, Checks::Failed)],
            Vec::new(),
            all_on(),
        ),
        T0,
    );
    let changes = source.look(&input(Vec::new(), Vec::new(), Vec::new(), all_on()), T0 + 1);
    assert!(changes.contains(&settle("github:build:acme/site#7")));
    assert!(changes.contains(&settle("github:review")));
}

#[test]
fn each_unread_mention_is_an_alert_that_does_not_wait() {
    let mut source = GithubAlerts::default();
    let mention = Mention {
        id: "101".to_string(),
        repo: "acme/site".to_string(),
    };
    let changes = source.look(
        &input(Vec::new(), Vec::new(), vec![mention.clone()], all_on()),
        T0,
    );
    assert_eq!(
        changes,
        [raise("github:mention:101", What::Mentioned, "acme/site")]
    );
    let gone = source.look(&input(Vec::new(), Vec::new(), Vec::new(), all_on()), T0 + 1);
    assert_eq!(gone, [settle("github:mention:101")]);
}

#[test]
fn only_the_chosen_projects_count() {
    let mut source = GithubAlerts::default();
    let settings = Settings {
        projects: vec!["acme/tools".to_string()],
        ..all_on()
    };
    let changes = source.look(
        &input(
            vec![pr("acme/site", 1, Checks::None)],
            vec![
                pr("acme/site", 2, Checks::Failed),
                pr("acme/tools", 3, Checks::Failed),
            ],
            Vec::new(),
            settings,
        ),
        T0,
    );
    assert_eq!(
        changes,
        [raise(
            "github:build:acme/tools#3",
            What::Failed,
            "acme/tools"
        )]
    );
}

#[test]
fn a_choice_that_is_off_raises_nothing() {
    let mut source = GithubAlerts::default();
    let settings = Settings {
        review: false,
        build_failed: true,
        mention: false,
        projects: Vec::new(),
    };
    let changes = source.look(
        &input(
            vec![pr("acme/site", 1, Checks::None)],
            Vec::new(),
            vec![Mention {
                id: "5".to_string(),
                repo: "acme/site".to_string(),
            }],
            settings,
        ),
        T0,
    );
    assert!(changes.is_empty());
}

#[test]
fn the_first_look_raises_at_most_five_and_the_rest_are_not_flooded_later() {
    let mut source = GithubAlerts::default();
    let mine: Vec<Pr> = (1..=8)
        .map(|n| pr("acme/site", n, Checks::Failed))
        .collect();
    let first = source.look(&input(Vec::new(), mine.clone(), Vec::new(), all_on()), T0);
    assert_eq!(first.len(), 5, "no flood of what was open before");
    let again = source.look(&input(Vec::new(), mine, Vec::new(), all_on()), T0 + 180_000);
    assert_eq!(
        again,
        [],
        "the three not raised stay quiet until they change"
    );
}

#[test]
fn a_count_that_grows_raises_the_review_again_with_the_new_name() {
    let mut source = GithubAlerts::default();
    source.look(
        &input(
            vec![pr("acme/site", 1, Checks::None)],
            Vec::new(),
            Vec::new(),
            all_on(),
        ),
        T0,
    );
    let grown = source.look(
        &input(
            vec![
                pr("acme/site", 1, Checks::None),
                pr("acme/site", 2, Checks::None),
            ],
            Vec::new(),
            Vec::new(),
            all_on(),
        ),
        T0 + 1,
    );
    assert_eq!(
        grown,
        [raise(
            "github:review",
            What::Waits,
            "2 reviews in acme/site"
        )]
    );
}
