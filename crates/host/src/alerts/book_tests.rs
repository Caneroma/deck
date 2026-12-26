//! The list of alerts: what waits comes first, at most 30, a day, a tap, and one
//! alert for each matter. Made-up times in milliseconds; no file, no device.

use super::{Book, DAY_MS, MAX_ALERTS, Right, What};

const T0: u64 = 1_000_000;

fn raise(book: &mut Book, key: &str, what: What, name: &str, at: u64) -> bool {
    book.raise(key, "Claude", what, name, Right::Chats, at)
}

#[test]
fn what_waits_comes_first_and_the_newest_comes_first_inside_each_group() {
    let mut book = Book::default();
    raise(&mut book, "chat:1", What::Done, "old done", T0);
    raise(&mut book, "chat:2", What::Failed, "failed", T0 + 1);
    raise(&mut book, "chat:3", What::Waits, "asks early", T0 + 2);
    raise(&mut book, "chat:4", What::Waits, "asks late", T0 + 9);
    raise(&mut book, "chat:5", What::Done, "new done", T0 + 5);

    let list = book.list();
    let names: Vec<&str> = list.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(
        names,
        ["asks late", "asks early", "new done", "failed", "old done"]
    );
    assert!(book.list()[0].needs_you());
    assert!(!book.list()[4].needs_you());
}

#[test]
fn an_alert_that_waits_goes_when_it_no_longer_waits() {
    let mut book = Book::default();
    raise(&mut book, "chat:1", What::Waits, "asks", T0);
    assert!(book.settle("chat:1"));
    assert!(book.list().is_empty());
    assert!(!book.settle("chat:1"), "nothing left to settle");
}

#[test]
fn there_are_at_most_thirty_and_the_oldest_other_goes_first() {
    let mut book = Book::default();
    raise(&mut book, "chat:0", What::Waits, "waiting", T0);
    for n in 1..=MAX_ALERTS as u64 + 5 {
        raise(
            &mut book,
            &format!("chat:{n}"),
            What::Done,
            &format!("done {n}"),
            T0 + n,
        );
    }
    let list = book.list();
    assert_eq!(list.len(), MAX_ALERTS);
    assert!(list[0].needs_you(), "what waits is kept");
    assert!(
        list.iter()
            .all(|a| a.name != "done 1" && a.name != "done 6"),
        "the six oldest others went"
    );
    assert!(list.iter().any(|a| a.name == "done 7"));
}

#[test]
fn the_same_matter_twice_is_one_alert_and_a_new_matter_replaces_it() {
    let mut book = Book::default();
    assert!(raise(&mut book, "chat:1", What::Failed, "run", T0));
    let first = book.list()[0].id;
    assert!(!raise(&mut book, "chat:1", What::Failed, "run", T0 + 9));
    assert_eq!(book.list().len(), 1);
    assert_eq!(book.list()[0].id, first, "the same alert keeps its number");

    assert!(raise(&mut book, "chat:1", What::Done, "run", T0 + 10));
    assert_eq!(book.list().len(), 1);
    assert_eq!(book.list()[0].what, What::Done);
}

#[test]
fn a_tap_clears_the_chosen_alerts_that_do_not_wait_and_leaves_what_waits() {
    let mut book = Book::default();
    raise(&mut book, "chat:1", What::Waits, "asks", T0);
    raise(&mut book, "chat:2", What::Done, "two", T0 + 1);
    raise(&mut book, "chat:3", What::Done, "three", T0 + 2);
    let id_of = |book: &Book, name: &str| {
        book.list()
            .iter()
            .find(|a| a.name == name)
            .expect("the alert")
            .id
    };
    let (waiting, two) = (id_of(&book, "asks"), id_of(&book, "two"));

    assert!(book.clear(&[waiting, two]));
    let list = book.list();
    let names: Vec<&str> = list.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(
        names,
        ["asks", "three"],
        "the waiting one stays, two is gone"
    );
    assert!(!book.clear(&[two, 999]), "nothing else to clear");
}

#[test]
fn clear_all_takes_every_alert_that_does_not_wait() {
    let mut book = Book::default();
    raise(&mut book, "chat:1", What::Waits, "asks", T0);
    raise(&mut book, "chat:2", What::Failed, "failed", T0);
    raise(&mut book, "chat:3", What::Done, "done", T0);
    assert!(book.clear_others());
    let list = book.list();
    let names: Vec<&str> = list.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["asks"]);
}

#[test]
fn an_alert_of_a_day_goes_and_a_waiting_one_stays() {
    let mut book = Book::default();
    raise(&mut book, "chat:1", What::Done, "day old", T0);
    raise(&mut book, "chat:2", What::Waits, "waiting", T0);
    assert!(!book.prune(T0 + DAY_MS - 1), "not yet a day");
    assert!(book.prune(T0 + DAY_MS));
    let list = book.list();
    let names: Vec<&str> = list.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["waiting"]);
}

#[test]
fn a_matter_raised_again_with_a_new_name_takes_the_new_name_and_keeps_its_place() {
    let mut book = Book::default();
    raise(
        &mut book,
        "github:review",
        What::Waits,
        "1 review in a/b",
        T0,
    );
    let changed = raise(
        &mut book,
        "github:review",
        What::Waits,
        "2 reviews in a/b",
        T0 + 5,
    );
    assert!(changed, "a new name is a change of the list");
    let list = book.list();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name, "2 reviews in a/b");
    assert_eq!(
        list[0].since_ms, T0,
        "the alert keeps the time it was raised"
    );
    assert!(!raise(
        &mut book,
        "github:review",
        What::Waits,
        "2 reviews in a/b",
        T0 + 9
    ));
}

#[test]
fn a_mention_is_told_as_mentioned_and_does_not_wait() {
    let mut book = Book::default();
    raise(&mut book, "github:mention:9", What::Mentioned, "a/b", T0);
    let alert = &book.list()[0];
    assert_eq!(alert.what.word(), "mentioned");
    assert!(!alert.needs_you());
}
