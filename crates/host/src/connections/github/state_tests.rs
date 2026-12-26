//! What the window reads of GitHub's state: each problem gets a short sentence that says
//! what to do, and none of them repeats what `gh` printed.

use super::{Problem, SIGN_OUT_LINE, Status, classify, sentence};

#[test]
fn an_answer_is_sorted_into_its_problem() {
    assert_eq!(
        classify("GraphQL: API rate limit exceeded for user"),
        Problem::TooOften
    );
    assert_eq!(
        classify(
            "Post https://api.github.com/graphql: dial tcp: lookup api.github.com: no such host"
        ),
        Problem::NoInternet
    );
    assert_eq!(
        classify("You are not logged into any GitHub hosts. To log in, run: gh auth login"),
        Problem::NotSignedIn
    );
    assert_eq!(classify("something else went wrong"), Problem::Failed);
}

#[test]
fn every_state_is_a_sentence_for_the_window_and_none_repeats_the_tool_output() {
    let states = [
        Status::NoGh,
        Status::NotSignedIn,
        Status::SignedIn("example-user".to_string()),
        Status::SigningIn("ABCD-1234".to_string()),
        Status::TooOften,
        Status::NoInternet,
        Status::Failed,
        Status::Unknown,
    ];
    for state in states {
        let text = sentence(&state);
        assert!(!text.is_empty(), "{state:?} has a sentence");
        assert!(!text.contains("rate limit") && !text.contains("dial tcp"));
    }
    assert!(sentence(&Status::SignedIn("example-user".to_string())).contains("example-user"));
    assert!(sentence(&Status::SigningIn("ABCD-1234".to_string())).contains("ABCD-1234"));
    assert!(sentence(&Status::NoGh).contains("gh"));
    assert_eq!(
        SIGN_OUT_LINE,
        "DrawerDeck only reads. To sign out, run gh auth logout."
    );
}
