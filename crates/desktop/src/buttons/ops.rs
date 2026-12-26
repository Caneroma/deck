//! The changes "Your Decks" makes to the stored buttons. Each one goes
//! through the host's `MacroStore`, which validates the whole set, writes the
//! file and tells the phones. Errors come back as plain sentences.

use deck_host::macros::places::Place;
use deck_host::macros::tiles::Size;
use deck_host::macros::{MacroDefinition, MacroStore};

use super::edit_model::group_of_page;
use super::model::{Item, page_of_group, stored_order_after};
use crate::macros::ops::describe;

/// A stored button and its place in the file, as deleting it recorded it.
pub type Removed = (usize, MacroDefinition);

/// Stores the order of `page`'s buttons as `items` puts them. The page's buttons
/// are written together at the place of its first one. Nothing is written when
/// the order is already the stored one.
pub fn write_page_order(
    store: &MacroStore,
    defs: &[MacroDefinition],
    items: &[Item],
) -> Result<(), String> {
    let new_page: Vec<String> = items
        .iter()
        .map(|item| match item {
            Item::Stored(id) => id.clone(),
        })
        .collect();
    if new_page.is_empty() {
        return Ok(());
    }
    let global: Vec<String> = defs.iter().map(|d| d.id.clone()).collect();
    let ordered = stored_order_after(&global, &new_page, &new_page);
    if ordered == global {
        return Ok(());
    }
    store.reorder(&ordered).map_err(describe)
}

/// Writes where the buttons `items` stand in the deck, `places` in their order,
/// each with its `sizes`: all of them in one write, so that the deck stays as it looks.
pub fn write_places(
    store: &MacroStore,
    items: &[Item],
    sizes: &[Size],
    places: &[Place],
) -> Result<(), String> {
    let moved: Vec<(String, Place, Size)> = items
        .iter()
        .zip(sizes)
        .zip(places)
        .map(|((Item::Stored(id), size), place)| (id.clone(), *place, *size))
        .collect();
    store.set_tiles(&moved).map_err(describe)
}

/// Deletes the stored button `id` and returns it with its place, for Undo.
pub fn delete_button(store: &MacroStore, id: &str) -> Result<Removed, String> {
    let defs = store.list();
    let index = defs
        .iter()
        .position(|d| d.id == id)
        .ok_or_else(|| "That button is no longer in the file".to_string())?;
    store.remove(id).map_err(describe)?;
    Ok((index, defs[index].clone()))
}

/// Deletes every stored button of `page` in one write, and returns them with
/// their places, for Undo. Nothing is written for a page with no stored buttons.
pub fn delete_page(
    store: &MacroStore,
    defs: &[MacroDefinition],
    page: &str,
) -> Result<Vec<Removed>, String> {
    let removed: Vec<Removed> = defs
        .iter()
        .enumerate()
        .filter(|(_, definition)| page_of_group(&definition.group) == page)
        .map(|(index, definition)| (index, definition.clone()))
        .collect();
    if removed.is_empty() {
        return Ok(removed);
    }
    let ids: Vec<&str> = removed.iter().map(|(_, d)| d.id.as_str()).collect();
    store.remove_many(&ids).map_err(describe)?;
    Ok(removed)
}

/// Puts deleted buttons back at their places, in one write.
pub fn restore(store: &MacroStore, entries: Vec<Removed>) -> Result<(), String> {
    store.restore(entries).map_err(describe)
}

/// Gives every stored button of `page` the page name `name`: the group they
/// share is renamed, and an ungrouped page takes the name as its group.
pub fn rename_page(
    store: &MacroStore,
    defs: &[MacroDefinition],
    page: &str,
    name: &str,
) -> Result<(), String> {
    let mut groups: Vec<&str> = Vec::new();
    for definition in defs {
        let group = definition.group.as_str();
        if page_of_group(group) == page && !groups.contains(&group) {
            groups.push(group);
        }
    }
    for group in groups {
        store.rename_group(group, name).map_err(describe)?;
    }
    Ok(())
}

/// Takes the stored button `id` to the end of the deck `page`. A deck without
/// stored buttons is written before `before`, the next deck that has some, so
/// that the decks keep their order.
pub fn move_button(
    store: &MacroStore,
    id: &str,
    page: &str,
    before: Option<&str>,
) -> Result<(), String> {
    let defs = store.list();
    let mut button = defs
        .iter()
        .find(|d| d.id == id)
        .cloned()
        .ok_or_else(|| "That button is no longer in the file".to_string())?;
    let others: Vec<&MacroDefinition> = defs.iter().filter(|d| d.id != id).collect();
    let on_page = |d: &&MacroDefinition| page_of_group(&d.group) == page;
    let group = others
        .iter()
        .find(|d| on_page(d))
        .map_or_else(|| group_of_page(page), |d| d.group.clone());
    let at = match others.iter().rposition(on_page) {
        Some(last) => last + 1,
        None => before
            .and_then(|name| others.iter().position(|d| page_of_group(&d.group) == name))
            .unwrap_or(others.len()),
    };
    let mut order: Vec<String> = others.iter().map(|d| d.id.clone()).collect();
    order.insert(at, id.to_string());
    if button.group != group {
        button.group = group;
        // In another deck it takes the first free place.
        button.place = Default::default();
        store.upsert(button).map_err(describe)?;
    }
    let stored: Vec<String> = store.list().into_iter().map(|d| d.id).collect();
    if order != stored {
        store.reorder(&order).map_err(describe)?;
    }
    Ok(())
}

/// Moves the stored buttons of `page` to just before the buttons of `before`
/// (the first page after it that has stored buttons), or to the end when None.
pub fn move_page(
    store: &MacroStore,
    defs: &[MacroDefinition],
    page: &str,
    before: Option<&str>,
) -> Result<(), String> {
    let before_group = before.and_then(|name| {
        defs.iter()
            .find(|d| page_of_group(&d.group) == name)
            .map(|d| d.group.clone())
    });
    let mut groups: Vec<&str> = Vec::new();
    for definition in defs {
        let group = definition.group.as_str();
        if page_of_group(group) == page && !groups.contains(&group) {
            groups.push(group);
        }
    }
    for group in groups {
        store
            .move_group_before(group, before_group.as_deref())
            .map_err(describe)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use deck_host::macros::{MacroRegistry, MacroService, MacroSettings};

    /// A store with the buttons of `toml`'s `[[macros]]` tables, in that order.
    fn store_with(dir: &std::path::Path, buttons: &[(&str, &str, &str)]) -> MacroStore {
        let mut text = String::new();
        for (id, label, group) in buttons {
            text.push_str(&format!(
                "[[macros]]\nid = \"{id}\"\nlabel = \"{label}\"\ngroup = \"{group}\"\ncommand = \"prog\"\n\n"
            ));
        }
        let registry = MacroRegistry::from_toml(&text).expect("valid buttons");
        let service = MacroService::new(registry, MacroSettings::default());
        MacroStore::new(dir.join("macros.toml"), service)
    }

    fn ids(store: &MacroStore) -> Vec<String> {
        store.list().into_iter().map(|d| d.id).collect()
    }

    fn stored(ids: &[&str]) -> Vec<Item> {
        ids.iter()
            .map(|id| Item::Stored((*id).to_string()))
            .collect()
    }

    #[test]
    fn moving_a_button_inside_its_page_writes_the_page_together_in_one_write() {
        let dir = tempfile::tempdir().expect("temp dir");
        // a and c share Everyday, with b of Stream between them.
        let store = store_with(
            dir.path(),
            &[
                ("a", "A", "Everyday"),
                ("b", "B", "Stream"),
                ("c", "C", "Everyday"),
            ],
        );
        let defs = store.list();
        write_page_order(&store, &defs, &stored(&["c", "a"])).expect("written");
        assert_eq!(ids(&store), ["c", "a", "b"]);
    }

    #[test]
    fn a_page_order_that_is_already_stored_writes_nothing() {
        let dir = tempfile::tempdir().expect("temp dir");
        let store = store_with(
            dir.path(),
            &[("a", "A", "Everyday"), ("b", "B", "Everyday")],
        );
        let defs = store.list();
        write_page_order(&store, &defs, &stored(&["a", "b"])).expect("no-op");
        assert_eq!(ids(&store), ["a", "b"]);
    }

    #[test]
    fn a_new_button_in_the_page_order_is_not_written() {
        let dir = tempfile::tempdir().expect("temp dir");
        let store = store_with(
            dir.path(),
            &[("a", "A", "Everyday"), ("b", "B", "Everyday")],
        );
        let defs = store.list();
        let items = vec![Item::Stored("b".into()), Item::Stored("a".into())];
        write_page_order(&store, &defs, &items).expect("written");
        assert_eq!(ids(&store), ["b", "a"]);
    }

    #[test]
    fn deleting_a_button_in_the_middle_restores_it_to_its_place() {
        let dir = tempfile::tempdir().expect("temp dir");
        let store = store_with(
            dir.path(),
            &[("a", "A", "E"), ("b", "B", "E"), ("c", "C", "E")],
        );
        let removed = delete_button(&store, "b").expect("deleted");
        assert_eq!(removed.0, 1);
        assert_eq!(ids(&store), ["a", "c"]);
        restore(&store, vec![removed]).expect("restored");
        assert_eq!(ids(&store), ["a", "b", "c"]);
    }

    #[test]
    fn deleting_a_page_and_undoing_it_puts_back_every_button_at_its_place() {
        let dir = tempfile::tempdir().expect("temp dir");
        let store = store_with(
            dir.path(),
            &[
                ("a", "A", "Stream"),
                ("x", "X", "Dev"),
                ("b", "B", "Stream"),
            ],
        );
        let defs = store.list();
        let removed = delete_page(&store, &defs, "Stream").expect("deleted");
        assert_eq!(ids(&store), ["x"]);
        assert_eq!(removed.iter().map(|(i, _)| *i).collect::<Vec<_>>(), [0, 2]);
        restore(&store, removed).expect("restored");
        assert_eq!(ids(&store), ["a", "x", "b"]);
    }

    #[test]
    fn renaming_a_page_renames_its_group_in_one_pass_and_the_ungrouped_page_takes_a_name() {
        let dir = tempfile::tempdir().expect("temp dir");
        let store = store_with(
            dir.path(),
            &[
                ("a", "A", "Everyday"),
                ("b", "B", ""),
                ("c", "C", "Everyday"),
            ],
        );
        let defs = store.list();
        rename_page(&store, &defs, "Everyday", "Music").expect("renamed");
        let groups: Vec<String> = store.list().into_iter().map(|d| d.group).collect();
        assert_eq!(groups, ["Music", "", "Music"]);
        let defs = store.list();
        rename_page(&store, &defs, "Buttons", "Notes").expect("renamed");
        let groups: Vec<String> = store.list().into_iter().map(|d| d.group).collect();
        assert_eq!(groups, ["Music", "Notes", "Music"]);
    }

    fn groups(store: &MacroStore) -> Vec<(String, String)> {
        store.list().into_iter().map(|d| (d.id, d.group)).collect()
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn a_button_taken_to_a_later_deck_goes_to_its_end_and_the_decks_keep_their_order() {
        let dir = tempfile::tempdir().expect("temp dir");
        let store = store_with(
            dir.path(),
            &[("a", "A", "One"), ("b", "B", "Two"), ("c", "C", "Three")],
        );
        move_button(&store, "a", "Three", None).expect("moved");
        assert_eq!(
            groups(&store),
            pairs(&[("b", "Two"), ("c", "Three"), ("a", "Three")])
        );
    }

    #[test]
    fn a_button_taken_to_a_deck_without_stored_buttons_stands_before_the_next_deck() {
        let dir = tempfile::tempdir().expect("temp dir");
        let store = store_with(
            dir.path(),
            &[("a", "A", "One"), ("b", "B", "One"), ("c", "C", "Three")],
        );
        move_button(&store, "a", "Two", Some("Three")).expect("moved");
        assert_eq!(
            groups(&store),
            pairs(&[("b", "One"), ("a", "Two"), ("c", "Three")])
        );
        move_button(&store, "a", "Buttons", None).expect("moved");
        assert_eq!(
            groups(&store),
            pairs(&[("b", "One"), ("c", "Three"), ("a", "")])
        );
    }

    #[test]
    fn moving_a_page_moves_its_buttons_before_the_next_stored_page_or_to_the_end() {
        let dir = tempfile::tempdir().expect("temp dir");
        let store = store_with(
            dir.path(),
            &[("a", "A", "One"), ("b", "B", "Two"), ("c", "C", "One")],
        );
        let defs = store.list();
        // One's two buttons go together before Two's button.
        move_page(&store, &defs, "One", Some("Two")).expect("moved");
        assert_eq!(ids(&store), ["a", "c", "b"]);
        // With no page after it, One goes to the end.
        let defs = store.list();
        move_page(&store, &defs, "One", None).expect("moved");
        assert_eq!(ids(&store), ["b", "a", "c"]);
    }
}
