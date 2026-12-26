//! The decisions of "Your Decks", with no egui types: which pages there
//! are and in what order, the items of a page (its stored buttons), the order
//! to write, and what a typed page name becomes.

/// The page that holds the buttons with no group.
pub const UNGROUPED_PAGE: &str = "Buttons";
/// The most characters a page name keeps.
pub const NAME_LIMIT: usize = 20;
/// The words about a deck, a set of buttons, that more than one place says.
pub const EMPTY_LINE: &str = "This deck is empty. Add its first button.";
pub const TAKEN_NAME: &str = "Another deck has this name.";
pub const LAST_STAYS: &str = "The last deck stays";
pub const ALL_DECKS: &str = "All decks";
/// The gap between two buttons of the deck, and the room the tray keeps round them.
pub const CELL_GAP: f32 = 12.0;

/// One thing in a page's deck: a stored button by its id. A new button is not
/// in the deck until "Add to my deck" stores it (`way`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Stored(String),
}

/// A deck without stored buttons, which the file of the buttons does not know:
/// its name and its place in the row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmptyDeck {
    pub name: String,
    pub place: usize,
}

/// A rectangle of the grid, in points, from the tray's top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// What a typed page name means.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameChange {
    /// Nothing to store: the name is empty or unchanged.
    Keep,
    /// Store this name.
    Use(String),
    /// Another page has this name: nothing is stored.
    Taken,
}

/// The page a stored group shows as: buttons with no group are "Buttons".
pub fn page_of_group(group: &str) -> &str {
    if group.is_empty() {
        UNGROUPED_PAGE
    } else {
        group
    }
}

/// The pages the stored buttons make, in the order their groups first appear.
/// `groups` holds the group of each stored button, in stored order.
pub fn stored_pages(groups: &[&str]) -> Vec<String> {
    let mut pages: Vec<String> = Vec::new();
    for group in groups {
        let page = page_of_group(group);
        if !pages.iter().any(|known| known == page) {
            pages.push(page.to_string());
        }
    }
    pages
}

/// The items of `page`: its stored buttons in stored order. `stored` holds each
/// stored button's id and page name, in stored order.
pub fn page_items(stored: &[(&str, &str)], page: &str) -> Vec<Item> {
    stored
        .iter()
        .filter(|(_, name)| *name == page)
        .map(|(id, _)| Item::Stored((*id).to_string()))
        .collect()
}

/// The stored order of all buttons after `page` is arranged as `new_page_order`
/// (its stored ids in their new order). The page's buttons are written together,
/// at the place of its first button. `global` is the stored order of every id.
pub fn stored_order_after(
    global: &[String],
    page_members: &[String],
    new_page_order: &[String],
) -> Vec<String> {
    let Some(first) = global.iter().position(|id| page_members.contains(id)) else {
        return global.to_vec();
    };
    let mut ordered: Vec<String> = global[..first].to_vec();
    ordered.extend(new_page_order.iter().cloned());
    ordered.extend(
        global[first..]
            .iter()
            .filter(|id| !page_members.contains(id))
            .cloned(),
    );
    ordered
}

/// The items after the button at `from` is moved to `to`, both as indexes of `items`.
pub fn moved<T: Clone>(items: &[T], from: usize, to: usize) -> Vec<T> {
    let mut out = items.to_vec();
    if from < out.len() {
        let item = out.remove(from);
        out.insert(to.min(out.len()), item);
    }
    out
}

/// The pages the window shows: the order it has, without pages that are gone
/// (neither stored nor window-only), and with stored pages it does not know yet
/// at the end. `window_only` holds the pages that exist without stored buttons:
/// new pages, and pages whose only buttons are new ones.
pub fn sync_pages(order: &[String], stored: &[String], window_only: &[String]) -> Vec<String> {
    let mut pages: Vec<String> = order
        .iter()
        .filter(|page| stored.contains(page) || window_only.contains(page))
        .cloned()
        .collect();
    for page in stored {
        if !pages.contains(page) {
            pages.push(page.clone());
        }
    }
    pages
}

/// What a typed name becomes for the page called `old`, given the names of the
/// other pages. The name is trimmed and kept to 20 characters; an empty name or
/// the same name keeps the old one.
pub fn resolve_name(typed: &str, old: &str, others: &[String]) -> NameChange {
    let name: String = typed.trim().chars().take(NAME_LIMIT).collect();
    if name.is_empty() || name == old {
        return NameChange::Keep;
    }
    if others.contains(&name) {
        return NameChange::Taken;
    }
    NameChange::Use(name)
}

/// The name a new deck gets: "New deck", or "New deck 2", "New deck 3" and so on
/// while the name is taken.
pub fn new_page_name(existing: &[String]) -> String {
    let mut number = 1;
    loop {
        let name = if number == 1 {
            "New deck".to_string()
        } else {
            format!("New deck {number}")
        };
        if !existing.contains(&name) {
            return name;
        }
        number += 1;
    }
}

/// The count a page's menu entry shows.
pub fn count_label(count: usize) -> String {
    match count {
        0 => "No buttons".to_string(),
        1 => "1 button".to_string(),
        n => format!("{n} buttons"),
    }
}

/// How long a finished run shows "Done" on its button, in milliseconds.
pub const DONE_MS: u64 = 1_600;
/// How long "Done" shows after a button's program was closed.
pub const CLOSED_MS: u64 = 3_000;

/// The last run of a button, as the window reads it from the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunOutcome {
    Running { started: u64 },
    Succeeded { finished: u64 },
    Failed,
    TimedOut,
}

/// What a button shows of its last run: the lamp and second line of the deck.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Nothing to show: no lamp, no second line.
    Ready,
    /// Running, with the time it has run.
    Running(String),
    /// Finished a moment ago.
    Done,
    /// Failed; the reason in plain words. It stays until the next run.
    Failed(&'static str),
}

/// What a button shows at `now` (milliseconds since the Unix epoch), given its last run.
pub fn status(last: Option<RunOutcome>, now: u64) -> Status {
    match last {
        None => Status::Ready,
        Some(RunOutcome::Running { started }) => {
            Status::Running(elapsed_label(now.saturating_sub(started)))
        }
        Some(RunOutcome::Succeeded { finished }) => {
            if now < finished + DONE_MS {
                Status::Done
            } else {
                Status::Ready
            }
        }
        Some(RunOutcome::Failed) => Status::Failed("Did not work"),
        Some(RunOutcome::TimedOut) => Status::Failed("Took too long"),
    }
}

/// A time in milliseconds as minutes and seconds, "0:05" or "2:05", and from
/// an hour on with the hours, "1:02:33".
pub fn elapsed_label(ms: u64) -> String {
    let seconds = ms / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn pages_come_from_the_stored_groups_in_their_first_order_and_ungrouped_is_buttons() {
        let groups = ["Everyday", "", "Stream", "Everyday", "", "Dev"];
        assert_eq!(
            stored_pages(&groups),
            strings(&["Everyday", "Buttons", "Stream", "Dev"])
        );
        assert!(stored_pages(&[]).is_empty());
    }

    #[test]
    fn a_page_shows_its_stored_buttons_together_in_stored_order() {
        // The stored order interleaves two pages; the page shows its own buttons in order.
        let stored = [
            ("a", "Everyday"),
            ("b", "Stream"),
            ("c", "Everyday"),
            ("d", "Buttons"),
        ];
        assert_eq!(
            page_items(&stored, "Everyday"),
            vec![Item::Stored("a".into()), Item::Stored("c".into())]
        );
        assert_eq!(
            page_items(&stored, "Buttons"),
            vec![Item::Stored("d".into())]
        );
        assert!(page_items(&stored, "Dev").is_empty());
    }

    #[test]
    fn the_stored_order_keeps_a_page_together_at_the_place_of_its_first_button() {
        let global = strings(&["a", "x", "b", "y", "c"]);
        let members = strings(&["a", "b", "c"]);
        // Reversed within the page: the page's buttons are written together, where a stood.
        let new_order = strings(&["c", "a", "b"]);
        assert_eq!(
            stored_order_after(&global, &members, &new_order),
            strings(&["c", "a", "b", "x", "y"])
        );
        // Unchanged order writes back the same list.
        assert_eq!(
            stored_order_after(&global, &members, &members),
            strings(&["a", "b", "c", "x", "y"])
        );
    }

    #[test]
    fn moving_takes_the_item_out_and_puts_it_at_the_new_index() {
        assert_eq!(moved(&[1, 2, 3, 4], 0, 2), vec![2, 3, 1, 4]);
        assert_eq!(moved(&[1, 2, 3, 4], 3, 0), vec![4, 1, 2, 3]);
        assert_eq!(moved(&[1, 2], 0, 9), vec![2, 1]);
    }

    #[test]
    fn the_window_keeps_its_page_order_and_adds_stored_pages_it_does_not_know() {
        let order = strings(&["Stream", "Gone", "Everyday", "New page"]);
        let stored = strings(&["Everyday", "Stream", "Dev"]);
        let window_only = strings(&["New page"]);
        assert_eq!(
            sync_pages(&order, &stored, &window_only),
            strings(&["Stream", "Everyday", "New page", "Dev"])
        );
    }

    #[test]
    fn a_typed_name_is_trimmed_kept_to_twenty_characters_and_refused_when_taken() {
        let others = strings(&["Stream", "Dev"]);
        assert_eq!(
            resolve_name("  Music  ", "Everyday", &others),
            NameChange::Use("Music".into())
        );
        assert_eq!(resolve_name("", "Everyday", &others), NameChange::Keep);
        assert_eq!(resolve_name("   ", "Everyday", &others), NameChange::Keep);
        assert_eq!(
            resolve_name("Everyday", "Everyday", &others),
            NameChange::Keep
        );
        assert_eq!(
            resolve_name("Stream", "Everyday", &others),
            NameChange::Taken
        );
        assert_eq!(
            resolve_name("abcdefghijklmnopqrstuvwxyz", "Everyday", &others),
            NameChange::Use("abcdefghijklmnopqrst".into())
        );
        // The page "Buttons" cannot get another page's name, and no page can take it while it exists.
        assert_eq!(
            resolve_name("Buttons", "Stream", &strings(&["Buttons"])),
            NameChange::Taken
        );
    }

    #[test]
    fn new_decks_are_numbered_while_the_name_is_taken() {
        assert_eq!(new_page_name(&[]), "New deck");
        assert_eq!(new_page_name(&strings(&["New deck"])), "New deck 2");
        assert_eq!(
            new_page_name(&strings(&["New deck", "New deck 2"])),
            "New deck 3"
        );
    }

    #[test]
    fn the_lines_about_a_set_of_buttons_call_it_a_deck() {
        assert_eq!(EMPTY_LINE, "This deck is empty. Add its first button.");
        assert_eq!(TAKEN_NAME, "Another deck has this name.");
        assert_eq!(LAST_STAYS, "The last deck stays");
        assert_eq!(ALL_DECKS, "All decks");
    }

    #[test]
    fn counts_read_one_button_or_many() {
        assert_eq!(count_label(0), "No buttons");
        assert_eq!(count_label(1), "1 button");
        assert_eq!(count_label(4), "4 buttons");
    }

    #[test]
    fn a_run_shows_its_lamp_and_second_line_as_the_phone_does() {
        // Running: the lamp moves and the time counts from the start, m:ss.
        assert_eq!(
            status(Some(RunOutcome::Running { started: 1_000 }), 6_000),
            Status::Running("0:05".into())
        );
        assert_eq!(elapsed_label(125_999), "2:05");
        assert_eq!(elapsed_label(3_599_000), "59:59");
        // A program can be open for hours.
        assert_eq!(elapsed_label(3_753_000), "1:02:33");
        assert_eq!(elapsed_label(36_000_000), "10:00:00");
        // Done shows for 1.6 seconds after it finishes, then the button is plain again.
        assert_eq!(
            status(Some(RunOutcome::Succeeded { finished: 1_000 }), 2_500),
            Status::Done
        );
        assert_eq!(
            status(Some(RunOutcome::Succeeded { finished: 1_000 }), 2_600),
            Status::Ready
        );
        // A failure stays until the next run; a timeout says so in plain words.
        assert_eq!(
            status(Some(RunOutcome::Failed), 99_000),
            Status::Failed("Did not work")
        );
        assert_eq!(
            status(Some(RunOutcome::TimedOut), 99_000),
            Status::Failed("Took too long")
        );
        assert_eq!(status(None, 0), Status::Ready);
    }
}
