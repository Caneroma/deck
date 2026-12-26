//! PC-owned page layout: which phone pages exist, in what order, and which are
//! switched on. Saved as `layout.toml` in the data directory and published to
//! every watcher of `STREAM_CONFIG` after each change.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use deck_protocol::{HostConfig, PageConfig};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;

/// Every page id the phone knows, in the default order.
pub const PAGE_IDS: [&str; 6] = ["usage", "system", "macros", "media", "keyboard", "touchpad"];

const FILE_HEADER: &str = "# DrawerDeck page layout, saved by DrawerDeck on this PC.\n";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LayoutError {
    #[error("{0}")]
    Invalid(&'static str),
    #[error("couldn't save the layout file")]
    Save,
}

/// The layout every PC starts with: all pages on, in the default order.
pub fn default_layout() -> HostConfig {
    HostConfig {
        revision: 1,
        pages: PAGE_IDS
            .iter()
            .map(|id| PageConfig {
                id: (*id).to_string(),
                enabled: true,
            })
            .collect(),
    }
}

/// Reads and changes the page layout stored in one `layout.toml` file.
pub struct LayoutStore {
    path: PathBuf,
    tx: watch::Sender<HostConfig>,
    write_lock: Mutex<()>,
}

impl LayoutStore {
    /// Loads the layout at `path`. A missing, unreadable, or invalid file gives
    /// the default layout, and the file is left as it is.
    pub fn load(path: PathBuf) -> Self {
        let initial = load_config(&path);
        let (tx, _receiver) = watch::channel(initial);
        Self {
            path,
            tx,
            write_lock: Mutex::new(()),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn current(&self) -> HostConfig {
        self.tx.borrow().clone()
    }

    pub fn subscribe(&self) -> watch::Receiver<HostConfig> {
        self.tx.subscribe()
    }

    /// Replaces the page list and saves it. Unknown ids are dropped, known ids
    /// left out are appended enabled, and at least one page must stay enabled.
    /// The revision goes up by one. Nothing changes when the save fails.
    pub fn set_pages(&self, pages: Vec<PageConfig>) -> Result<HostConfig, LayoutError> {
        let _guard = self.lock_writes();
        let normalised = normalise(&pages)?;
        let next = HostConfig {
            revision: self.current().revision.saturating_add(1),
            pages: normalised,
        };
        write_atomic(&self.path, &file_text(&next)).map_err(|_| LayoutError::Save)?;
        self.tx.send_replace(next.clone());
        Ok(next)
    }

    fn lock_writes(&self) -> MutexGuard<'_, ()> {
        self.write_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// Keeps the listed order, drops unknown ids, appends missing known ids enabled,
/// and refuses duplicates or a layout with every page off.
fn normalise(pages: &[PageConfig]) -> Result<Vec<PageConfig>, LayoutError> {
    let mut ordered: Vec<PageConfig> = Vec::with_capacity(PAGE_IDS.len());
    for page in pages {
        if !PAGE_IDS.contains(&page.id.as_str()) {
            continue;
        }
        if ordered.iter().any(|kept| kept.id == page.id) {
            return Err(LayoutError::Invalid("each page may be listed once"));
        }
        ordered.push(page.clone());
    }
    for id in PAGE_IDS {
        if !ordered.iter().any(|page| page.id == id) {
            ordered.push(PageConfig {
                id: id.to_string(),
                enabled: true,
            });
        }
    }
    if !ordered.iter().any(|page| page.enabled) {
        return Err(LayoutError::Invalid("keep at least one page on"));
    }
    Ok(ordered)
}

#[derive(Serialize, Deserialize)]
struct LayoutFile {
    #[serde(default)]
    revision: u64,
    #[serde(default)]
    pages: Vec<FilePage>,
}

#[derive(Serialize, Deserialize)]
struct FilePage {
    id: String,
    #[serde(default = "enabled_by_default")]
    enabled: bool,
}

fn enabled_by_default() -> bool {
    true
}

fn file_text(config: &HostConfig) -> String {
    let file = LayoutFile {
        revision: config.revision,
        pages: config
            .pages
            .iter()
            .map(|page| FilePage {
                id: page.id.clone(),
                enabled: page.enabled,
            })
            .collect(),
    };
    let body = toml::to_string(&file).unwrap_or_default();
    format!("{FILE_HEADER}{body}")
}

fn load_config(path: &Path) -> HostConfig {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return default_layout(),
        Err(_) => {
            tracing::warn!("layout file could not be read; using the default layout");
            return default_layout();
        }
    };
    let file: LayoutFile = match toml::from_str(&text) {
        Ok(file) => file,
        Err(_) => {
            tracing::warn!("layout file is not valid; using the default layout");
            return default_layout();
        }
    };
    let pages: Vec<PageConfig> = file
        .pages
        .into_iter()
        .map(|page| PageConfig {
            id: page.id,
            enabled: page.enabled,
        })
        .collect();
    match normalise(&pages) {
        Ok(pages) => HostConfig {
            revision: file.revision.max(1),
            pages,
        },
        Err(_) => {
            tracing::warn!("layout file has no enabled page; using the default layout");
            default_layout()
        }
    }
}

/// Writes `text` to a temp file beside `path` and renames it over `path`. Unix
/// files are owner-only.
pub(crate) fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let temp = path.with_extension("toml.tmp");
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
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    written
}
