//! Editable macro catalog. Each change is validated as a whole, written to
//! `macros.toml` atomically, and then published to the live service.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::icons::sniff_icon_mime;
use super::places::{self, Place, Placed};
use super::registry::MAX_LABEL_CHARS;
use super::service::referenced_icons;
use super::tiles::{self, Size};
use super::{MacroDefinition, MacroError, MacroRegistry, MacroService};

const BACKUP_SUFFIX: &str = ".bak";
const TEMP_SUFFIX: &str = ".tmp";
const COPY_SUFFIX: &str = " copy";
const MAX_SLUG_CHARS: usize = 50;
const SAVE_FAILED: &str = "couldn't save the macros file";
const TILES_COPY: &str = "macros-before-tiles.toml";
const ICONS_UNAVAILABLE: &str = "site icons are not available on this PC";

/// Reads and changes the macro catalog stored in one `macros.toml` file.
pub struct MacroStore {
    path: PathBuf,
    service: MacroService,
    write_lock: Mutex<()>,
}

impl MacroStore {
    pub fn new(path: PathBuf, service: MacroService) -> Self {
        Self {
            path,
            service,
            write_lock: Mutex::new(()),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Current catalog in order, with command data included. Desktop use only.
    pub fn list(&self) -> Vec<MacroDefinition> {
        self.service.definitions()
    }

    /// Replaces the macro with the same id in place, or appends a new one.
    pub fn upsert(&self, definition: MacroDefinition) -> Result<(), MacroError> {
        let _guard = self.lock_writes();
        let mut definitions = self.service.definitions();
        match definitions
            .iter()
            .position(|existing| existing.id == definition.id)
        {
            Some(index) => definitions[index] = definition,
            None => definitions.push(definition),
        }
        self.commit(definitions)
    }

    pub fn remove(&self, id: &str) -> Result<(), MacroError> {
        let _guard = self.lock_writes();
        let mut definitions = self.service.definitions();
        let index = position_of(&definitions, id)?;
        definitions.remove(index);
        self.commit(definitions)
    }

    /// Deletes every macro in `ids` in one write. Nothing changes when one id is
    /// unknown or the write fails; an empty list writes nothing.
    pub fn remove_many(&self, ids: &[&str]) -> Result<(), MacroError> {
        let _guard = self.lock_writes();
        if ids.is_empty() {
            return Ok(());
        }
        let mut definitions = self.service.definitions();
        for id in ids {
            position_of(&definitions, id)?;
        }
        definitions.retain(|definition| !ids.contains(&definition.id.as_str()));
        self.commit(definitions)
    }

    /// Sets the order. `ids` must name every macro exactly once.
    pub fn reorder(&self, ids: &[String]) -> Result<(), MacroError> {
        let _guard = self.lock_writes();
        let current = self.service.definitions();
        if ids.len() != current.len() {
            return Err(MacroError::InvalidConfig(
                "reorder must list every macro exactly once".to_string(),
            ));
        }
        let mut ordered = Vec::with_capacity(ids.len());
        for id in ids {
            let index = position_of(&current, id)?;
            if ordered.iter().any(|done: &MacroDefinition| done.id == *id) {
                return Err(MacroError::InvalidConfig(
                    "reorder must list every macro exactly once".to_string(),
                ));
            }
            ordered.push(current[index].clone());
        }
        self.commit(ordered)
    }

    /// Gives every button of group `from` the group name `to`, in one write. An
    /// empty `to` moves them to the ungrouped page.
    pub fn rename_group(&self, from: &str, to: &str) -> Result<(), MacroError> {
        let _guard = self.lock_writes();
        let to = to.trim();
        let mut definitions = self.service.definitions();
        if !definitions
            .iter()
            .any(|definition| definition.group == from)
        {
            return Err(MacroError::NotFound(from.to_string()));
        }
        if from == to {
            return Ok(());
        }
        for definition in definitions
            .iter_mut()
            .filter(|definition| definition.group == from)
        {
            definition.group = to.to_string();
        }
        self.commit(definitions)
    }

    /// Moves every button of group `group` together, in their order, to just
    /// before the first button of group `before`; `None` moves them to the end.
    /// One write.
    pub fn move_group_before(&self, group: &str, before: Option<&str>) -> Result<(), MacroError> {
        let _guard = self.lock_writes();
        let current = self.service.definitions();
        if !current.iter().any(|definition| definition.group == group) {
            return Err(MacroError::NotFound(group.to_string()));
        }
        if before == Some(group) {
            return Ok(());
        }
        let (moving, mut ordered): (Vec<MacroDefinition>, Vec<MacroDefinition>) = current
            .into_iter()
            .partition(|definition| definition.group == group);
        let at = match before {
            None => ordered.len(),
            Some(target) => ordered
                .iter()
                .position(|definition| definition.group == target)
                .ok_or_else(|| MacroError::NotFound(target.to_string()))?,
        };
        let tail = ordered.split_off(at);
        ordered.extend(moving);
        ordered.extend(tail);
        self.commit(ordered)
    }

    /// Writes where buttons stand in the tile arrangement, in one write: `at`,
    /// and `size` only when it is not the button's normal one. An id that is not
    /// there, or a size the button does not have, is refused and nothing is written.
    /// The first change that adds tiles to a file without them keeps that file, once,
    /// beside it (`macros-before-tiles.toml`).
    pub fn set_tiles(&self, moved: &[(String, Place, Size)]) -> Result<(), MacroError> {
        let _guard = self.lock_writes();
        if moved.is_empty() {
            return Ok(());
        }
        let mut definitions = self.service.definitions();
        let mut decks: Vec<String> = Vec::new();
        for (id, at, size) in moved {
            let index = position_of(&definitions, id)?;
            let sizes = tiles::sizes_for(&definitions[index]);
            if !sizes.contains(size) {
                return Err(MacroError::InvalidConfig(format!(
                    "{id} cannot be {} by {}",
                    size.wide, size.high
                )));
            }
            if !decks.contains(&definitions[index].group) {
                decks.push(definitions[index].group.clone());
            }
            let placed = &mut definitions[index].place;
            placed.at = Some(*at);
            placed.size = (*size != sizes[0]).then_some(*size);
        }
        // The old places of every button of those decks go in the same write: the
        // tiles are what the file holds from now on (the kept copy has the old ones).
        for definition in &mut definitions {
            if decks.contains(&definition.group) {
                definition.place.phone = None;
                definition.place.tablet = None;
            }
        }
        keep_before_tiles(&self.path)?;
        self.commit(definitions)
    }

    /// Puts deleted buttons back at the places they had. Each entry is the index
    /// the button had in the list before it was deleted. Entries go in order of
    /// index, so each one lands at its old place; an index past the end appends.
    /// A button keeps its place in a grid when that is still free, and gets the
    /// first free one else. One write; nothing is written when `entries` is empty.
    pub fn restore(&self, mut entries: Vec<(usize, MacroDefinition)>) -> Result<(), MacroError> {
        if entries.is_empty() {
            return Ok(());
        }
        let _guard = self.lock_writes();
        let mut definitions = self.service.definitions();
        entries.sort_by_key(|(index, _)| *index);
        for (index, mut definition) in entries {
            places::keep_where_free(&mut definition, &definitions);
            let at = index.min(definitions.len());
            definitions.insert(at, definition);
        }
        self.commit(definitions)
    }

    /// Adds a copy of `id` right after it, with a new id and the label plus " copy".
    /// Returns the new id.
    pub fn duplicate(&self, id: &str) -> Result<String, MacroError> {
        let _guard = self.lock_writes();
        let mut definitions = self.service.definitions();
        let index = position_of(&definitions, id)?;
        let mut copy = definitions[index].clone();
        // A copy takes the first free place, not the one of what it copies; its size stays.
        copy.place = Placed {
            size: copy.place.size,
            ..Placed::default()
        };
        copy.label = copy_label(&copy.label);
        copy.id = Self::new_id(&copy.label);
        let new_id = copy.id.clone();
        definitions.insert(index + 1, copy);
        self.commit(definitions)?;
        Ok(new_id)
    }

    /// Replaces the live catalog with the file on disk. A broken file is
    /// refused and the current catalog stays.
    pub fn reload_from_file(&self) -> Result<(), MacroError> {
        let _guard = self.lock_writes();
        let registry = MacroRegistry::load(&self.path)?;
        self.service.replace_registry(registry);
        Ok(())
    }

    /// Stores `bytes` as the site icon of macro `id`. `mime` must name the type
    /// the bytes actually are. Icons the macro no longer uses are deleted.
    pub fn set_site_icon(&self, id: &str, bytes: &[u8], mime: &str) -> Result<(), MacroError> {
        let _guard = self.lock_writes();
        if sniff_icon_mime(bytes) != Some(mime) {
            return Err(MacroError::InvalidConfig(
                "the icon type does not match its content".to_string(),
            ));
        }
        let icons = self
            .service
            .icons()
            .ok_or_else(|| MacroError::InvalidConfig(ICONS_UNAVAILABLE.to_string()))?;
        let hash = icons.write(bytes)?;
        let mut definitions = self.service.definitions();
        let index = position_of(&definitions, id)?;
        definitions[index].site_icon = Some(hash);
        self.commit(definitions)
    }

    /// Removes the site icon of macro `id`. The icon file is deleted when no
    /// other macro uses it.
    pub fn clear_site_icon(&self, id: &str) -> Result<(), MacroError> {
        let _guard = self.lock_writes();
        let mut definitions = self.service.definitions();
        let index = position_of(&definitions, id)?;
        definitions[index].site_icon = None;
        self.commit(definitions)
    }

    /// A new id made from `label`: lowercase letters, digits and hyphens, with
    /// a random eight character suffix so it does not collide with an existing id.
    pub fn new_id(label: &str) -> String {
        let suffix = uuid::Uuid::new_v4().simple().to_string();
        format!("{}-{}", slugify(label), &suffix[..8])
    }

    fn lock_writes(&self) -> MutexGuard<'_, ()> {
        self.write_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Validates the whole new set, writes it to disk, then publishes it.
    /// Nothing changes in memory when the file cannot be written.
    fn commit(&self, definitions: Vec<MacroDefinition>) -> Result<(), MacroError> {
        let registry = MacroRegistry::from_definitions(definitions)?;
        write_atomic(&self.path, registry.to_toml().as_bytes())?;
        if let Some(icons) = self.service.icons() {
            icons.sweep(&referenced_icons(registry.macros()));
        }
        self.service.replace_registry(registry);
        Ok(())
    }
}

fn position_of(definitions: &[MacroDefinition], id: &str) -> Result<usize, MacroError> {
    definitions
        .iter()
        .position(|definition| definition.id == id)
        .ok_or_else(|| MacroError::NotFound(id.to_string()))
}

fn copy_label(label: &str) -> String {
    let keep = MAX_LABEL_CHARS - COPY_SUFFIX.chars().count();
    let base: String = label.trim().chars().take(keep).collect();
    format!("{}{COPY_SUFFIX}", base.trim_end())
}

fn slugify(label: &str) -> String {
    let mut slug = String::new();
    for ch in label.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.truncate(MAX_SLUG_CHARS);
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        "macro".to_string()
    } else {
        slug
    }
}

/// Writes `bytes` to a temp file beside `path`, copies the current file to the
/// backup name, then renames the temp file over `path`.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), MacroError> {
    let result = write_atomic_io(path, bytes);
    result.map_err(|_| MacroError::InvalidConfig(SAVE_FAILED.to_string()))
}

fn write_atomic_io(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let temp = sibling(path, TEMP_SUFFIX);
    let _ = fs::remove_file(&temp);
    let written = (|| {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        if path.exists() {
            fs::copy(path, sibling(path, BACKUP_SUFFIX))?;
        }
        fs::rename(&temp, path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    written
}

/// Before the first write that puts tiles into a file that has none, keeps the
/// file as it is, once, beside it. An existing copy is never written over.
fn keep_before_tiles(path: &Path) -> Result<(), MacroError> {
    let copy = path.with_file_name(TILES_COPY);
    if copy.exists() {
        return Ok(());
    }
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err(MacroError::InvalidConfig(SAVE_FAILED.to_string())),
    };
    let has_tiles = std::str::from_utf8(&bytes)
        .ok()
        .and_then(|text| MacroRegistry::from_toml(text).ok())
        .is_some_and(|registry| {
            registry
                .macros()
                .iter()
                .any(|d| d.place.at.is_some() || d.place.size.is_some())
        });
    if has_tiles {
        return Ok(());
    }
    write_new_copy(&copy, &bytes).map_err(|_| MacroError::InvalidConfig(SAVE_FAILED.to_string()))
}

/// Writes a file that must not exist yet, owner-only on Unix. A link or a file
/// already there is an error and is left as it is.
fn write_new_copy(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if written.is_err() {
        let _ = fs::remove_file(path);
    }
    written
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}
