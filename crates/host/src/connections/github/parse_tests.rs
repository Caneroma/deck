//! The answers of `gh` read by the parsers: invented, made-up answers in the shapes
//! `gh` gives. No real account, repository or token is in here.

use super::{Checks, ParseError, parse_graphql, parse_login, parse_mentions, parse_user_login};

const GRAPH: &str = r#"{"data":{
  "reviews":{"nodes":[
    {"number":12,"title":"Add a page","repository":{"nameWithOwner":"acme/site"}},
    {"number":4,"title":"Fix a link","repository":{"nameWithOwner":"acme/tools"}},
    {}
  ]},
  "mine":{"nodes":[
    {"number":7,"title":"Mine failing","repository":{"nameWithOwner":"acme/site"},
     "commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"FAILURE"}}}]}},
    {"number":8,"title":"Mine passing","repository":{"nameWithOwner":"acme/site"},
     "commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"SUCCESS"}}}]}},
    {"number":9,"title":"Mine running","repository":{"nameWithOwner":"acme/tools"},
     "commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"PENDING"}}}]}},
    {"number":10,"title":"Mine errored","repository":{"nameWithOwner":"acme/tools"},
     "commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"ERROR"}}}]}},
    {"number":11,"title":"No checks","repository":{"nameWithOwner":"acme/tools"},
     "commits":{"nodes":[{"commit":{"statusCheckRollup":null}}]}}
  ]}
}}"#;

#[test]
fn reviews_and_my_pull_requests_are_read_with_their_checks() {
    let graph = parse_graphql(GRAPH).expect("parses");
    let reviews: Vec<(u64, &str)> = graph
        .reviews
        .iter()
        .map(|p| (p.number, p.repo.as_str()))
        .collect();
    assert_eq!(
        reviews,
        [(12, "acme/site"), (4, "acme/tools")],
        "a node without a number is skipped"
    );
    let checks: Vec<(u64, Checks)> = graph.mine.iter().map(|p| (p.number, p.checks)).collect();
    assert_eq!(
        checks,
        [
            (7, Checks::Failed),
            (8, Checks::Passed),
            (9, Checks::Pending),
            (10, Checks::Failed),
            (11, Checks::None)
        ]
    );
}

#[test]
fn an_answer_with_errors_is_not_read_as_empty() {
    let text = r#"{"data":null,"errors":[{"message":"API rate limit exceeded"}]}"#;
    assert_eq!(parse_graphql(text), Err(ParseError::Shape));
    assert_eq!(parse_graphql("not json"), Err(ParseError::Shape));
}

#[test]
fn only_mentions_are_kept_from_the_notifications() {
    let text = r#"[
      {"id":"101","reason":"mention","repository":{"full_name":"acme/site"},"subject":{"title":"Question","type":"Issue"}},
      {"id":"102","reason":"review_requested","repository":{"full_name":"acme/site"},"subject":{"title":"Other","type":"PullRequest"}},
      {"id":"103","reason":"mention","repository":{"full_name":"acme/tools"},"subject":{"title":"Thread","type":"Issue"}}
    ]"#;
    let mentions = parse_mentions(text).expect("parses");
    let got: Vec<(&str, &str)> = mentions
        .iter()
        .map(|m| (m.id.as_str(), m.repo.as_str()))
        .collect();
    assert_eq!(got, [("101", "acme/site"), ("103", "acme/tools")]);
    assert_eq!(parse_mentions("{}"), Err(ParseError::Shape));
}

#[test]
fn the_login_comes_from_the_active_github_host_that_is_signed_in() {
    let signed = r#"{"hosts":{"github.com":[{"state":"success","active":true,"host":"github.com","login":"example-user","gitProtocol":"https"}]}}"#;
    assert_eq!(parse_login(signed).as_deref(), Some("example-user"));
    let not_active =
        r#"{"hosts":{"github.com":[{"state":"success","active":false,"login":"other"}]}}"#;
    assert_eq!(parse_login(not_active), None);
    let failed = r#"{"hosts":{"github.com":[{"state":"error","active":true,"login":"x"}]}}"#;
    assert_eq!(parse_login(failed), None);
    assert_eq!(parse_login("{}"), None);
}

#[test]
fn the_older_way_gives_the_login_as_plain_text() {
    assert_eq!(
        parse_user_login("example-user\n").as_deref(),
        Some("example-user")
    );
    assert_eq!(parse_user_login("  \n"), None);
}
