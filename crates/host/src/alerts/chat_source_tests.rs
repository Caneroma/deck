//! What the AI chats raise: what waits, what failed, and what is done after it worked
//! for at least 30 seconds. Made-up times in milliseconds.

use deck_protocol::ChatState;

use super::{ChatAlerts, WORKED_FOR_DONE_MS};
use crate::alerts::Source;
use crate::alerts::book::{Change, Right, What};
use crate::chats::ChatView;

const T0: u64 = 5_000_000;

fn view(id: u64, state: ChatState) -> ChatView {
    ChatView {
        id,
        program: "Claude",
        title: format!("chat {id}"),
        state,
        since_ms: T0,
    }
}

fn raise(id: u64, what: What) -> Change {
    Change::Raise {
        key: format!("chat:{id}"),
        source: "Claude".to_string(),
        what,
        name: format!("chat {id}"),
        right: Right::Chats,
    }
}

#[test]
fn a_chat_that_asks_raises_what_waits_and_settles_when_it_stops_asking() {
    let mut source = ChatAlerts::default();
    assert_eq!(
        source.look(&[view(1, ChatState::NeedsYou)], T0),
        [raise(1, What::Waits)]
    );
    assert_eq!(
        source.look(&[view(1, ChatState::Working)], T0 + 1000),
        [Change::Settle {
            key: "chat:1".into()
        }]
    );
    assert!(
        source
            .look(&[view(1, ChatState::Working)], T0 + 2000)
            .is_empty()
    );
}

#[test]
fn a_failed_chat_raises_failed_once() {
    let mut source = ChatAlerts::default();
    assert_eq!(
        source.look(&[view(2, ChatState::Working)], T0),
        Vec::<Change>::new()
    );
    assert_eq!(
        source.look(&[view(2, ChatState::Failed)], T0 + 1000),
        [raise(2, What::Failed)]
    );
    assert!(
        source
            .look(&[view(2, ChatState::Failed)], T0 + 2000)
            .is_empty()
    );
}

#[test]
fn a_chat_that_worked_for_thirty_seconds_and_is_done_raises_done() {
    let mut source = ChatAlerts::default();
    source.look(&[view(3, ChatState::Working)], T0);
    assert_eq!(
        source.look(&[view(3, ChatState::Done)], T0 + WORKED_FOR_DONE_MS),
        [raise(3, What::Done)]
    );
}

#[test]
fn a_chat_that_worked_less_than_thirty_seconds_is_done_without_an_alert() {
    let mut source = ChatAlerts::default();
    source.look(&[view(4, ChatState::Working)], T0);
    assert!(
        source
            .look(&[view(4, ChatState::Done)], T0 + WORKED_FOR_DONE_MS - 1)
            .is_empty()
    );
}

#[test]
fn the_work_of_several_turns_counts_together() {
    let mut source = ChatAlerts::default();
    // 10 s of work, a question in between, then 21 s more: 31 s in all.
    source.look(&[view(5, ChatState::Working)], T0);
    source.look(&[view(5, ChatState::NeedsYou)], T0 + 10_000);
    source.look(&[view(5, ChatState::Working)], T0 + 12_000);
    assert_eq!(
        source.look(&[view(5, ChatState::Done)], T0 + 33_000),
        [raise(5, What::Done)]
    );
}

#[test]
fn turns_that_add_up_to_less_than_thirty_seconds_are_done_without_an_alert() {
    let mut source = ChatAlerts::default();
    source.look(&[view(8, ChatState::Working)], T0);
    source.look(&[view(8, ChatState::NeedsYou)], T0 + 10_000);
    source.look(&[view(8, ChatState::Working)], T0 + 12_000);
    assert!(
        source
            .look(&[view(8, ChatState::Done)], T0 + 25_000)
            .iter()
            .all(|change| !matches!(
                change,
                Change::Raise {
                    what: What::Done,
                    ..
                }
            ))
    );
}

#[test]
fn a_chat_that_leaves_the_list_settles_what_it_asked() {
    let mut source = ChatAlerts::default();
    source.look(&[view(6, ChatState::NeedsYou)], T0);
    assert_eq!(
        source.look(&[], T0 + 1000),
        [Change::Settle {
            key: "chat:6".into()
        }]
    );
}

#[test]
fn a_stopped_chat_raises_nothing() {
    let mut source = ChatAlerts::default();
    source.look(&[view(7, ChatState::Working)], T0);
    assert!(
        source
            .look(&[view(7, ChatState::Stopped)], T0 + 60_000)
            .is_empty()
    );
}

#[test]
fn a_matter_the_person_has_switched_off_is_not_raised() {
    let mut source = ChatAlerts::default();
    let told = |_: &str, what: What| what != What::Waits;
    assert!(
        source
            .look_told(&[view(1, ChatState::NeedsYou)], T0, &told)
            .is_empty(),
        "what waits is switched off"
    );
    assert_eq!(
        source.look_told(
            &[view(1, ChatState::NeedsYou), view(2, ChatState::Failed)],
            T0,
            &told
        ),
        [raise(2, What::Failed)],
        "what failed is still told"
    );
}

#[test]
fn the_choice_is_asked_for_each_program_and_matter() {
    let mut source = ChatAlerts::default();
    let asked = std::cell::RefCell::new(Vec::new());
    let told = |program: &str, what: What| {
        asked.borrow_mut().push((program.to_string(), what));
        true
    };
    source.look_told(&[view(1, ChatState::NeedsYou)], T0, &told);
    assert_eq!(
        asked.borrow().as_slice(),
        [("Claude".to_string(), What::Waits)]
    );
}
