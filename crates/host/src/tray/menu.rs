//! The icon's menu as plain data: its rows, their words, the connected devices, and what a click on a row asks for.
//!
//! General rule: **a row never changes between plain and list; it gets another id.** KDE makes one action for each row id
//! and reads `children-display` only when it makes it, so a row that turned into a list under its old id would never
//! show its list. The count is `DEVICES_PLAIN` while no device is connected and `DEVICES_LIST` while one is.
//!
//! KDE fetches a list's rows when it is opened the first time, and after that only when LayoutUpdated names the list's
//! id. So every list whose rows change is announced (`layouts_to_announce`), not only the root.
//!
//! A device has two rows: its own (a list with one entry) and the entry `Disconnect`. The ids of the rows are kept for
//! each device for as long as the app runs, so a row keeps its id while the list does not change, and a click on a row
//! of a device that has left names nothing.

use super::Signal;

/// The root of the menu.
pub const ROOT: i32 = 0;
/// The count while no device is connected: plain, with no list.
pub const DEVICES_PLAIN: i32 = 1;
pub const LINE: i32 = 2;
pub const OPEN: i32 = 3;
pub const QUIT: i32 = 4;
/// The row under the line in the devices' list: opens the window at Devices.
pub const DEVICES_WINDOW: i32 = 5;
/// The line in the devices' list. Ids are unique in a dbusmenu, so it is not `LINE`.
pub const DEVICES_LINE: i32 = 6;
/// The count while devices are connected: a list of them.
pub const DEVICES_LIST: i32 = 7;

/// The first id of a device's rows. A device with the index `n` has the row `DEVICE_BASE + 2n` and its entry
/// `DEVICE_BASE + 2n + 1`.
const DEVICE_BASE: i32 = 100;

/// A device with a connection open, by its id and the name Devices shows for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
}

/// The room KDE needs after the words of a row that opens a list: its arrow is drawn over the end of the words, and the
/// menu is only as wide as the text (KDE's style sizes it from the label). Two em spaces.
const LIST_ROOM: &str = "\u{2003}\u{2003}";

/// What one row is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    /// Words that only say something: soft, with no list.
    Said(String),
    /// Words with a list under them.
    Submenu(String),
    Line,
    Action(&'static str),
}

/// The label a row has on the bus: a list row gets its room (`LIST_ROOM`), and a `_` in the words is written twice,
/// because on the bus a single `_` marks a mnemonic. The app keeps the words as they are; only this is sent.
pub fn bus_label(row: &Row) -> String {
    let (words, room) = match row {
        Row::Said(words) => (words.as_str(), ""),
        Row::Submenu(words) => (words.as_str(), LIST_ROOM),
        Row::Action(words) => (*words, ""),
        Row::Line => ("", ""),
    };
    format!("{}{room}", words.replace('_', "__"))
}

/// The first row's words for the number of devices with a connection open.
pub fn devices_line(count: usize) -> String {
    match count {
        0 => "No device connected".to_string(),
        1 => "1 device connected".to_string(),
        many => format!("{many} devices connected"),
    }
}

/// The connected devices and the ids their rows have.
#[derive(Debug, Default)]
pub struct Menu {
    /// Every device that has had rows, in the order they got them. An id is never given to another device.
    made: Vec<String>,
    /// The devices with a connection open, sorted by name and then by id.
    connected: Vec<Device>,
}

impl Menu {
    /// Takes the devices with a connection open, in the order of the names shown (then of the ids). Returns whether
    /// the menu changed: a device came or left, or a name changed.
    pub fn set_devices(&mut self, devices: &[Device]) -> bool {
        let mut next = devices.to_vec();
        next.sort_by(|left, right| (&left.name, &left.id).cmp(&(&right.name, &right.id)));
        for device in &next {
            if !self.made.contains(&device.id) {
                self.made.push(device.id.clone());
            }
        }
        if next == self.connected {
            return false;
        }
        self.connected = next;
        true
    }

    /// How many devices have a connection open.
    pub fn count(&self) -> usize {
        self.connected.len()
    }

    /// The count row now: plain with no device, a list with devices.
    fn count_row(&self) -> i32 {
        if self.connected.is_empty() {
            DEVICES_PLAIN
        } else {
            DEVICES_LIST
        }
    }

    /// The children of the row `parent`, in order.
    pub fn children(&self, parent: i32) -> Vec<i32> {
        match parent {
            ROOT => vec![self.count_row(), LINE, OPEN, QUIT],
            DEVICES_LIST if !self.connected.is_empty() => {
                let mut ids: Vec<i32> = self
                    .connected
                    .iter()
                    .filter_map(|device| self.row_id(&device.id))
                    .collect();
                ids.push(DEVICES_LINE);
                ids.push(DEVICES_WINDOW);
                ids
            }
            id => match self.device_for(id) {
                Some((_, false)) => vec![id + 1],
                _ => Vec::new(),
            },
        }
    }

    /// The row `id` now; `None` when the menu has no such row.
    pub fn row(&self, id: i32) -> Option<Row> {
        match id {
            DEVICES_PLAIN if self.connected.is_empty() => Some(Row::Said(devices_line(0))),
            DEVICES_LIST if !self.connected.is_empty() => {
                Some(Row::Submenu(devices_line(self.count())))
            }
            LINE | DEVICES_LINE => Some(Row::Line),
            OPEN => Some(Row::Action("Open DrawerDeck")),
            QUIT => Some(Row::Action("Quit")),
            DEVICES_WINDOW if !self.connected.is_empty() => Some(Row::Action("Devices ...")),
            id => match self.device_for(id)? {
                (device, false) => Some(Row::Submenu(device.name.clone())),
                (_, true) => Some(Row::Action("Disconnect")),
            },
        }
    }

    /// Every id the menu can have, below the root.
    pub fn ids(&self) -> Vec<i32> {
        let mut ids = vec![
            ROOT,
            DEVICES_PLAIN,
            DEVICES_LIST,
            LINE,
            OPEN,
            QUIT,
            DEVICES_WINDOW,
            DEVICES_LINE,
        ];
        for device in &self.connected {
            if let Some(id) = self.row_id(&device.id) {
                ids.extend([id, id + 1]);
            }
        }
        ids
    }

    /// The lists whose rows change with the devices: the root, the devices' list and each device's row. Each is
    /// announced with LayoutUpdated, so that KDE fetches the rows of an opened list again.
    pub fn layouts_to_announce(&self) -> Vec<i32> {
        let mut parents = vec![ROOT];
        if !self.connected.is_empty() {
            parents.push(DEVICES_LIST);
            for device in &self.connected {
                parents.extend(self.row_id(&device.id));
            }
        }
        parents
    }

    /// What a click on the row `id` asks of the app; `None` when it asks nothing.
    pub fn clicked(&self, id: i32) -> Option<Signal> {
        match id {
            OPEN => Some(Signal::Open),
            QUIT => Some(Signal::Quit),
            DEVICES_WINDOW => Some(Signal::Devices),
            id => match self.device_for(id)? {
                (device, true) => Some(Signal::Disconnect(device.id.clone())),
                (_, false) => None,
            },
        }
    }

    fn row_id(&self, device_id: &str) -> Option<i32> {
        let index = self.made.iter().position(|made| made == device_id)?;
        Some(DEVICE_BASE + 2 * i32::try_from(index).ok()?)
    }

    /// The connected device that the row `id` belongs to, and whether `id` is its Disconnect entry.
    fn device_for(&self, id: i32) -> Option<(&Device, bool)> {
        let offset = id.checked_sub(DEVICE_BASE).filter(|offset| *offset >= 0)?;
        let index = usize::try_from(offset / 2).ok()?;
        let device_id = self.made.get(index)?;
        let device = self
            .connected
            .iter()
            .find(|device| &device.id == device_id)?;
        Some((device, offset % 2 == 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str, name: &str) -> Device {
        Device {
            id: id.to_string(),
            name: name.to_string(),
        }
    }

    fn list(menu: &Menu, parent: i32) -> Vec<i32> {
        menu.children(parent)
    }

    #[test]
    fn the_first_row_counts_the_connected_devices() {
        assert_eq!(devices_line(0), "No device connected");
        assert_eq!(devices_line(1), "1 device connected");
        assert_eq!(devices_line(2), "2 devices connected");
        assert_eq!(devices_line(11), "11 devices connected");
    }

    #[test]
    fn with_no_device_the_row_is_said_and_has_no_list() {
        let menu = Menu::default();
        assert_eq!(
            menu.row(DEVICES_PLAIN),
            Some(Row::Said("No device connected".to_string()))
        );
        assert!(list(&menu, DEVICES_PLAIN).is_empty());
        assert_eq!(
            list(&menu, ROOT),
            vec![DEVICES_PLAIN, LINE, OPEN, QUIT],
            "the root keeps its rows"
        );
        assert_eq!(menu.row(ROOT), None);
        assert_eq!(
            menu.row(DEVICES_WINDOW),
            None,
            "Devices ... is listed only under a device"
        );
        assert_eq!(menu.row(7), None);
    }

    #[test]
    fn with_devices_the_row_opens_their_list_with_a_line_and_devices() {
        let mut menu = Menu::default();
        assert!(menu.set_devices(&[device("b", "Tablet"), device("a", "Pixel 9")]));
        assert_eq!(
            menu.row(DEVICES_LIST),
            Some(Row::Submenu("2 devices connected".to_string()))
        );
        let rows = list(&menu, DEVICES_LIST);
        assert_eq!(rows.len(), 4, "two devices, a line and Devices");
        assert_eq!(rows[2], DEVICES_LINE);
        assert_eq!(rows[3], DEVICES_WINDOW);
        assert_ne!(DEVICES_LINE, LINE, "a line has one id in a dbusmenu");
        assert_eq!(menu.row(DEVICES_LINE), Some(Row::Line));
        assert_eq!(
            menu.row(rows[0]),
            Some(Row::Submenu("Pixel 9".to_string())),
            "sorted by name"
        );
        assert_eq!(menu.row(rows[1]), Some(Row::Submenu("Tablet".to_string())));
        assert_eq!(
            list(&menu, rows[0]),
            vec![rows[0] + 1],
            "a device opens one entry"
        );
        assert_eq!(menu.row(rows[0] + 1), Some(Row::Action("Disconnect")));
        assert_eq!(menu.row(DEVICES_WINDOW), Some(Row::Action("Devices ...")));
        assert_eq!(menu.row(LINE), Some(Row::Line));
    }

    #[test]
    fn devices_are_listed_by_the_name_shown_then_by_id() {
        let mut menu = Menu::default();
        menu.set_devices(&[device("a", "Tablet"), device("b", "Pixel 9")]);
        let rows = list(&menu, DEVICES_LIST);
        assert_eq!(menu.row(rows[0]), Some(Row::Submenu("Pixel 9".to_string())));
        assert_eq!(menu.row(rows[1]), Some(Row::Submenu("Tablet".to_string())));
        menu.set_devices(&[device("two", "Pixel 9"), device("one", "Pixel 9")]);
        let rows = list(&menu, DEVICES_LIST);
        assert_eq!(
            menu.clicked(rows[0] + 1),
            Some(Signal::Disconnect("one".to_string()))
        );
        assert_eq!(
            menu.clicked(rows[1] + 1),
            Some(Signal::Disconnect("two".to_string()))
        );
    }

    #[test]
    fn a_device_with_the_same_name_as_another_has_its_own_row() {
        let mut menu = Menu::default();
        menu.set_devices(&[device("one", "Pixel 9"), device("two", "Pixel 9")]);
        let rows = list(&menu, DEVICES_LIST);
        assert_ne!(rows[0], rows[1]);
        assert_eq!(menu.row(rows[0]), menu.row(rows[1]));
        assert_eq!(
            menu.clicked(rows[1] + 1),
            Some(Signal::Disconnect("two".to_string()))
        );
        assert_eq!(
            menu.clicked(rows[0] + 1),
            Some(Signal::Disconnect("one".to_string()))
        );
    }

    #[test]
    fn ids_stay_while_the_list_does_not_change_and_a_name_change_is_a_change() {
        let mut menu = Menu::default();
        assert!(menu.set_devices(&[device("a", "Pixel 9")]));
        let before = list(&menu, DEVICES_LIST);
        assert!(
            !menu.set_devices(&[device("a", "Pixel 9")]),
            "the same list changes nothing"
        );
        assert_eq!(list(&menu, DEVICES_LIST), before);
        assert!(
            menu.set_devices(&[device("a", "Pixel 10")]),
            "a new name is a change"
        );
        assert_eq!(list(&menu, DEVICES_LIST), before, "the row keeps its id");
        assert_eq!(
            menu.row(before[0]),
            Some(Row::Submenu("Pixel 10".to_string()))
        );
    }

    #[test]
    fn a_device_that_comes_back_keeps_its_id_and_a_new_one_gets_another() {
        let mut menu = Menu::default();
        menu.set_devices(&[device("a", "Pixel 9")]);
        let first = list(&menu, DEVICES_LIST)[0];
        menu.set_devices(&[]);
        menu.set_devices(&[device("b", "Tablet"), device("a", "Pixel 9")]);
        let rows = list(&menu, DEVICES_LIST);
        assert!(rows.contains(&first), "a comes back with its id");
        assert_eq!(rows.iter().filter(|id| **id == first).count(), 1);
        let tablet = rows
            .iter()
            .copied()
            .find(|id| *id != first && *id != LINE && *id != DEVICES_WINDOW);
        assert!(tablet.is_some_and(|id| id != first));
    }

    #[test]
    fn a_list_row_has_room_after_its_words_and_a_plain_row_has_not() {
        assert_eq!(
            bus_label(&Row::Submenu("1 device connected".to_string())),
            "1 device connected\u{2003}\u{2003}"
        );
        assert_eq!(
            bus_label(&Row::Said("No device connected".to_string())),
            "No device connected"
        );
        assert_eq!(bus_label(&Row::Action("Quit")), "Quit");
    }

    #[test]
    fn an_underscore_in_a_device_name_is_written_twice_on_the_bus() {
        let mut menu = Menu::default();
        menu.set_devices(&[device("a", "Pixel_9")]);
        let row = menu
            .row(menu.children(menu.children(ROOT)[0])[0])
            .expect("the device row");
        assert_eq!(
            row,
            Row::Submenu("Pixel_9".to_string()),
            "the app keeps the name"
        );
        assert_eq!(bus_label(&row), "Pixel__9\u{2003}\u{2003}");
        menu.set_devices(&[device("a", "_")]);
        let row = menu
            .row(menu.children(menu.children(ROOT)[0])[0])
            .expect("the device row");
        assert_eq!(bus_label(&row), "__\u{2003}\u{2003}");
    }

    #[test]
    fn the_count_gets_another_id_when_it_becomes_a_list() {
        let mut menu = Menu::default();
        let plain = menu.children(ROOT)[0];
        assert_eq!(plain, DEVICES_PLAIN);
        menu.set_devices(&[device("a", "Pixel 9")]);
        let list_id = menu.children(ROOT)[0];
        assert_eq!(list_id, DEVICES_LIST, "a list has its own id");
        assert_eq!(
            menu.row(plain),
            None,
            "the plain row is gone while there is a list"
        );
        menu.set_devices(&[]);
        assert_eq!(
            menu.children(ROOT)[0],
            DEVICES_PLAIN,
            "and back to the plain row"
        );
        assert_eq!(menu.row(DEVICES_LIST), None);
    }

    #[test]
    fn every_list_whose_rows_change_is_announced() {
        let mut menu = Menu::default();
        assert_eq!(menu.layouts_to_announce(), [ROOT]);
        menu.set_devices(&[device("a", "Pixel 9")]);
        let row = menu.children(DEVICES_LIST)[0];
        assert_eq!(menu.layouts_to_announce(), [ROOT, DEVICES_LIST, row]);
        menu.set_devices(&[]);
        assert_eq!(menu.layouts_to_announce(), [ROOT]);
    }

    #[test]
    fn the_root_and_the_plain_rows_ask_for_one_thing_each() {
        let menu = Menu::default();
        assert_eq!(menu.clicked(OPEN), Some(Signal::Open));
        assert_eq!(menu.clicked(QUIT), Some(Signal::Quit));
        assert_eq!(menu.clicked(DEVICES_WINDOW), Some(Signal::Devices));
        for id in [ROOT, DEVICES_LIST, LINE, DEVICES_LINE, 7, -1] {
            assert_eq!(menu.clicked(id), None, "{id}");
        }
    }

    #[test]
    fn a_press_on_a_device_that_has_just_left_does_nothing() {
        let mut menu = Menu::default();
        menu.set_devices(&[device("a", "Pixel 9")]);
        let row = list(&menu, DEVICES_LIST)[0];
        assert_eq!(
            menu.clicked(row + 1),
            Some(Signal::Disconnect("a".to_string()))
        );
        assert_eq!(
            menu.clicked(row),
            None,
            "a device row opens a list, it asks nothing"
        );
        menu.set_devices(&[]);
        assert_eq!(menu.clicked(row + 1), None);
        assert_eq!(menu.row(row + 1), None);
        assert_eq!(menu.row(row), None);
    }

    #[test]
    fn the_ids_are_listed_for_the_panel() {
        let mut menu = Menu::default();
        menu.set_devices(&[device("a", "Pixel 9")]);
        let row = list(&menu, DEVICES_LIST)[0];
        let ids = menu.ids();
        for id in [
            ROOT,
            DEVICES_LIST,
            LINE,
            DEVICES_LINE,
            OPEN,
            QUIT,
            DEVICES_WINDOW,
            row,
            row + 1,
        ] {
            assert!(ids.contains(&id), "{id}");
        }
    }
}

/// A model of KDE's importer (plasma-workspace libdbusmenuqt/dbusmenuimporter.cpp, read 2026-12-26), as far as the
/// menu depends on it: an action per row id, made once with its `children-display`; one level per GetLayout; the rows
/// of a list fetched when it is opened the first time, and after that only when LayoutUpdated names its id; an action
/// whose id is gone is removed with its list.
#[cfg(test)]
mod kde_importer {
    use std::collections::BTreeMap;

    use super::*;

    #[derive(Debug, Clone)]
    struct Action {
        label: String,
        enabled: bool,
        /// Set when the action is made. KDE does not change it afterwards.
        submenu: bool,
        children: Vec<i32>,
        fetched: bool,
    }

    #[derive(Default)]
    struct Importer {
        actions: BTreeMap<i32, Action>,
    }

    /// The words of a label as the user reads them: without the room a list row has on the bus.
    fn words(label: &str) -> &str {
        label.trim_end_matches('\u{2003}')
    }

    impl Importer {
        /// The first GetLayout of the root.
        fn start(menu: &Menu) -> Self {
            let mut importer = Importer::default();
            importer.actions.insert(
                ROOT,
                Action {
                    label: String::new(),
                    enabled: true,
                    submenu: true,
                    children: Vec::new(),
                    fetched: false,
                },
            );
            importer.layout(menu, ROOT);
            importer
        }

        /// GetLayout(parent, 1): the children as the menu gives them now.
        fn layout(&mut self, menu: &Menu, parent: i32) {
            let mut kept = Vec::new();
            for id in menu.children(parent) {
                let Some(row) = menu.row(id) else { continue };
                // the label as the bus sends it, with the room of a list row
                let label = bus_label(&row);
                let enabled = !matches!(row, Row::Said(_));
                let submenu = matches!(row, Row::Submenu(_));
                match self.actions.get_mut(&id) {
                    // known: the words follow the menu, the kind of the row does not change
                    Some(action) => {
                        action.label = label;
                        action.enabled = enabled;
                    }
                    None => {
                        self.actions.insert(
                            id,
                            Action {
                                label,
                                enabled,
                                submenu,
                                children: Vec::new(),
                                fetched: false,
                            },
                        );
                    }
                }
                kept.push(id);
            }
            let old = self
                .actions
                .get(&parent)
                .map(|action| action.children.clone())
                .unwrap_or_default();
            for id in old.into_iter().filter(|id| !kept.contains(id)) {
                self.remove(id);
            }
            if let Some(action) = self.actions.get_mut(&parent) {
                action.children = kept;
                action.fetched = true;
            }
        }

        fn remove(&mut self, id: i32) {
            if let Some(action) = self.actions.remove(&id) {
                for child in action.children {
                    self.remove(child);
                }
            }
        }

        /// LayoutUpdated for each announced parent that KDE knows.
        fn updated(&mut self, menu: &Menu) {
            for parent in menu.layouts_to_announce() {
                if self.actions.contains_key(&parent) {
                    self.layout(menu, parent);
                }
            }
        }

        /// The rows the user sees under the root now, as (id, label).
        fn root_rows(&self) -> Vec<(i32, String)> {
            self.shown(ROOT)
        }

        fn shown(&self, parent: i32) -> Vec<(i32, String)> {
            self.actions.get(&parent).map_or_else(Vec::new, |action| {
                action
                    .children
                    .iter()
                    .map(|id| (*id, words(&self.actions[id].label).to_string()))
                    .collect()
            })
        }

        /// The user opens a row: a list that is not a list does nothing, a list is fetched the first time.
        fn open(&mut self, menu: &Menu, id: i32) -> Vec<(i32, String)> {
            let Some(action) = self.actions.get(&id) else {
                return Vec::new();
            };
            if !action.submenu {
                return Vec::new();
            }
            if !action.fetched {
                self.layout(menu, id);
            }
            self.shown(id)
        }

        /// What the user sees, is a row the menu still has, and asks the app for on a click.
        fn click(&self, menu: &Menu, id: i32) -> Option<Signal> {
            let seen = self
                .actions
                .values()
                .any(|action| action.children.contains(&id));
            if seen { menu.clicked(id) } else { None }
        }
    }

    /// The first row under the root: the count, plain or as a list.
    fn count_row(importer: &Importer) -> (i32, String) {
        importer
            .root_rows()
            .into_iter()
            .next()
            .expect("the count row")
    }

    /// The names the opened list shows for its devices, with each device's id of Disconnect.
    fn opened_devices(menu: &Menu, importer: &mut Importer) -> Vec<(String, i32)> {
        let (count, _) = count_row(importer);
        let mut devices = Vec::new();
        for (row, name) in importer.open(menu, count) {
            if name == "line" || name == "Devices ..." || name.is_empty() {
                continue;
            }
            let entries = importer.open(menu, row);
            let entry = entries
                .first()
                .map(|(id, _)| *id)
                .expect("a device opens its entry");
            devices.push((name, entry));
        }
        devices
    }

    fn device(id: &str, name: &str) -> Device {
        Device {
            id: id.to_string(),
            name: name.to_string(),
        }
    }

    /// The menu changes as the app tells it, then the panel hears each LayoutUpdated.
    fn change(menu: &mut Menu, importer: &mut Importer, devices: &[Device]) {
        menu.set_devices(devices);
        importer.updated(menu);
    }

    #[test]
    fn kde_shows_the_list_of_devices_through_every_change() {
        let mut menu = Menu::default();
        let mut kde = Importer::start(&menu);

        // none: the count is plain and has no list
        let (count, words) = count_row(&kde);
        assert_eq!(words, "No device connected");
        assert!(!kde.actions[&count].submenu);
        assert!(kde.open(&menu, count).is_empty());

        // one: the count is a list from now on, with the device in it
        change(&mut menu, &mut kde, &[device("a", "Pixel 9")]);
        let (count, words) = count_row(&kde);
        assert_eq!(words, "1 device connected");
        assert!(kde.actions[&count].submenu, "the count became a list");
        assert!(
            kde.actions[&count].label.ends_with("\u{2003}\u{2003}"),
            "a list row has its room"
        );
        let shown = opened_devices(&menu, &mut kde);
        assert_eq!(names(&shown), ["Pixel 9"]);
        assert_eq!(
            kde.click(&menu, shown[0].1),
            Some(Signal::Disconnect("a".to_string()))
        );

        // two, opened: both, and Disconnect names the right one
        change(
            &mut menu,
            &mut kde,
            &[device("a", "Pixel 9"), device("b", "Tablet")],
        );
        let shown = opened_devices(&menu, &mut kde);
        assert_eq!(names(&shown), ["Pixel 9", "Tablet"]);
        let tablet = shown[1].1;
        assert_eq!(
            kde.click(&menu, tablet),
            Some(Signal::Disconnect("b".to_string()))
        );

        // one leaves: the list that was opened shows the one that is left
        change(&mut menu, &mut kde, &[device("a", "Pixel 9")]);
        let shown = opened_devices(&menu, &mut kde);
        assert_eq!(names(&shown), ["Pixel 9"]);

        // renamed: the list shows the new name, with the same Disconnect
        change(&mut menu, &mut kde, &[device("a", "Pixel 10")]);
        let shown = opened_devices(&menu, &mut kde);
        assert_eq!(names(&shown), ["Pixel 10"]);
        assert_eq!(
            kde.click(&menu, shown[0].1),
            Some(Signal::Disconnect("a".to_string()))
        );

        // none again: plain
        change(&mut menu, &mut kde, &[]);
        let (count, words) = count_row(&kde);
        assert_eq!(words, "No device connected");
        assert!(!kde.actions[&count].submenu);

        // one again: the list comes back and shows the device
        change(&mut menu, &mut kde, &[device("a", "Pixel 10")]);
        let shown = opened_devices(&menu, &mut kde);
        assert_eq!(names(&shown), ["Pixel 10"]);
        assert_eq!(
            kde.click(&menu, shown[0].1),
            Some(Signal::Disconnect("a".to_string()))
        );
    }

    fn names(shown: &[(String, i32)]) -> Vec<&str> {
        shown.iter().map(|(name, _)| name.as_str()).collect()
    }
}
