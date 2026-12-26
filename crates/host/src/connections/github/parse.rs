//! Reads what `gh` answers, pure: the review and pull-request answer of GraphQL, the
//! notifications (only mentions are kept), and the login of the signed-in account. The
//! shapes are `gh`'s; a value that is not there is skipped, a broken answer is an error.

use serde_json::Value;

/// A pull request as the alerts need it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pr {
    pub repo: String,
    pub number: u64,
    pub title: String,
    pub checks: Checks,
}

/// The state of the checks of the last commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checks {
    Failed,
    Passed,
    Pending,
    None,
}

/// What the pull requests answer: the reviews asked for, and my own open pull requests.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Graph {
    pub reviews: Vec<Pr>,
    pub mine: Vec<Pr>,
}

/// An unread mention: the thread's id and its project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mention {
    pub id: String,
    pub repo: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    Shape,
}

/// The answer of the one GraphQL question: `reviews` and `mine` are its two searches.
pub fn parse_graphql(text: &str) -> Result<Graph, ParseError> {
    let value: Value = serde_json::from_str(text).map_err(|_| ParseError::Shape)?;
    let errors = value.get("errors").and_then(Value::as_array);
    if errors.is_some_and(|errors| !errors.is_empty()) {
        return Err(ParseError::Shape);
    }
    let data = value.get("data").ok_or(ParseError::Shape)?;
    Ok(Graph {
        reviews: nodes(data.get("reviews"))?,
        mine: nodes(data.get("mine"))?,
    })
}

fn nodes(search: Option<&Value>) -> Result<Vec<Pr>, ParseError> {
    let list = search
        .and_then(|search| search.get("nodes"))
        .and_then(Value::as_array)
        .ok_or(ParseError::Shape)?;
    Ok(list.iter().filter_map(pull_request).collect())
}

fn pull_request(node: &Value) -> Option<Pr> {
    let number = node.get("number")?.as_u64()?;
    let repo = node.get("repository")?.get("nameWithOwner")?.as_str()?;
    let title = node
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let state = node
        .get("commits")
        .and_then(|commits| commits.get("nodes"))
        .and_then(Value::as_array)
        .and_then(|commits| commits.first())
        .and_then(|commit| commit.get("commit"))
        .and_then(|commit| commit.get("statusCheckRollup"))
        .and_then(|rollup| rollup.get("state"))
        .and_then(Value::as_str);
    Some(Pr {
        repo: repo.to_string(),
        number,
        title: title.to_string(),
        checks: checks_of(state),
    })
}

fn checks_of(state: Option<&str>) -> Checks {
    match state {
        Some("FAILURE" | "ERROR") => Checks::Failed,
        Some("SUCCESS") => Checks::Passed,
        Some("PENDING" | "EXPECTED") => Checks::Pending,
        _ => Checks::None,
    }
}

/// The unread mentions among the notifications.
pub fn parse_mentions(text: &str) -> Result<Vec<Mention>, ParseError> {
    let list: Vec<Value> = serde_json::from_str(text).map_err(|_| ParseError::Shape)?;
    Ok(list
        .iter()
        .filter(|item| item.get("reason").and_then(Value::as_str) == Some("mention"))
        .filter_map(|item| {
            let id = item.get("id")?.as_str()?;
            let repo = item.get("repository")?.get("full_name")?.as_str()?;
            Some(Mention {
                id: id.to_string(),
                repo: repo.to_string(),
            })
        })
        .collect())
}

/// The login of the active github.com account that is signed in, from
/// `gh auth status --json hosts`. None when there is none.
pub fn parse_login(text: &str) -> Option<String> {
    let value: Value = serde_json::from_str(text).ok()?;
    value
        .get("hosts")?
        .get("github.com")?
        .as_array()?
        .iter()
        .find(|entry| {
            entry.get("active").and_then(Value::as_bool) == Some(true)
                && entry.get("state").and_then(Value::as_str) == Some("success")
        })?
        .get("login")?
        .as_str()
        .map(str::to_string)
}

/// The login of `gh api user --jq .login`, for an older `gh` without the status as JSON.
pub fn parse_user_login(text: &str) -> Option<String> {
    let login = text.trim();
    (!login.is_empty() && !login.contains(char::is_whitespace)).then(|| login.to_string())
}

#[cfg(test)]
#[path = "parse_tests.rs"]
mod tests;
