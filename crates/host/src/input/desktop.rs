//! The desktop actions of the touchpad's three fingers and the numpad's page: show all
//! windows, show the desktop, the next and previous desktop, and switch programs.
//! What the PC presses for each is set here; the phone only names the action.

use std::sync::Mutex;

use deck_protocol::{DesktopActionKind, Modifier};

use super::{InputController, InputError};

/// The keys one action presses when no shortcut service is asked (or is not there).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// A chord: the modifiers, then the key, pressed and let go.
    Chord(&'static [Modifier], &'static str),
    /// One modifier pressed alone and let go.
    Modifier(Modifier),
}

/// What an action presses on Windows (`windows`) or elsewhere. None for an unspecified action.
pub fn press_for(action: DesktopActionKind, windows: bool) -> Option<Press> {
    let press = match (action, windows) {
        (DesktopActionKind::Unspecified, _) => return None,
        (DesktopActionKind::AllWindows, true) => Press::Chord(&[Modifier::Meta], "tab"),
        // The Super key alone opens the overview on GNOME and most other desktops.
        (DesktopActionKind::AllWindows, false) => Press::Modifier(Modifier::Meta),
        (DesktopActionKind::ShowDesktop, _) => Press::Chord(&[Modifier::Meta], "d"),
        (DesktopActionKind::NextDesktop, true) => {
            Press::Chord(&[Modifier::Ctrl, Modifier::Meta], "right")
        }
        (DesktopActionKind::PreviousDesktop, true) => {
            Press::Chord(&[Modifier::Ctrl, Modifier::Meta], "left")
        }
        (DesktopActionKind::NextDesktop, false) => {
            Press::Chord(&[Modifier::Ctrl, Modifier::Alt], "right")
        }
        (DesktopActionKind::PreviousDesktop, false) => {
            Press::Chord(&[Modifier::Ctrl, Modifier::Alt], "left")
        }
        (DesktopActionKind::SwitchPrograms, _) => Press::Chord(&[Modifier::Alt], "tab"),
    };
    Some(press)
}

/// The name KDE's shortcut service knows the action by.
#[cfg(target_os = "linux")]
pub fn kde_shortcut(action: DesktopActionKind) -> Option<&'static str> {
    match action {
        DesktopActionKind::Unspecified => None,
        DesktopActionKind::AllWindows => Some("Overview"),
        DesktopActionKind::ShowDesktop => Some("Show Desktop"),
        DesktopActionKind::NextDesktop => Some("Switch to Next Desktop"),
        DesktopActionKind::PreviousDesktop => Some("Switch to Previous Desktop"),
        DesktopActionKind::SwitchPrograms => Some("Walk Through Windows"),
    }
}

/// Whether `XDG_CURRENT_DESKTOP` names KDE (its value may list several, separated by colons).
#[cfg(target_os = "linux")]
pub fn is_kde(current_desktop: &str) -> bool {
    current_desktop
        .split(':')
        .any(|part| part.eq_ignore_ascii_case("KDE"))
}

/// Does one desktop action on the PC. The input controller has already checked the scope and
/// the action; errors are dropped by the caller, as for every input event.
pub trait Desktop: Send + Sync {
    fn perform(&self, action: DesktopActionKind, keys: InputController) -> Result<(), InputError>;
}

/// Presses the keys of `press` through the controller, so that held keys stay down.
pub fn press_keys(press: Press, keys: &InputController) -> Result<(), InputError> {
    match press {
        Press::Chord(modifiers, key) => keys.press_chord(modifiers, key),
        Press::Modifier(modifier) => keys.press_modifier(modifier),
    }
}

/// Windows and other desktops without a shortcut service: the keys of `press_for`.
#[derive(Debug, Clone, Copy)]
pub struct ChordDesktop {
    pub windows: bool,
}

impl Desktop for ChordDesktop {
    fn perform(&self, action: DesktopActionKind, keys: InputController) -> Result<(), InputError> {
        match press_for(action, self.windows) {
            Some(press) => press_keys(press, &keys),
            None => Err(InputError::InvalidEvent(
                "desktop action must be specified".to_string(),
            )),
        }
    }
}

/// Used where no desktop can be reached: an action is refused and nothing is pressed.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnsupportedDesktop;

impl Desktop for UnsupportedDesktop {
    fn perform(
        &self,
        _action: DesktopActionKind,
        _keys: InputController,
    ) -> Result<(), InputError> {
        Err(InputError::Unsupported(
            "desktop actions need Linux or Windows".to_string(),
        ))
    }
}

/// `--dev`: counts the actions that were asked for and presses nothing.
#[derive(Debug, Default)]
pub struct PretendDesktop {
    counts: Mutex<[usize; 6]>,
}

impl PretendDesktop {
    /// How many times this action was asked for.
    pub fn count(&self, action: DesktopActionKind) -> usize {
        self.lock()[action as usize]
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, [usize; 6]> {
        self.counts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Desktop for PretendDesktop {
    fn perform(&self, action: DesktopActionKind, _keys: InputController) -> Result<(), InputError> {
        if action == DesktopActionKind::Unspecified {
            return Err(InputError::InvalidEvent(
                "desktop action must be specified".to_string(),
            ));
        }
        self.lock()[action as usize] += 1;
        Ok(())
    }
}

/// The desktop of this PC.
#[cfg(target_os = "linux")]
pub fn platform_desktop() -> std::sync::Arc<dyn Desktop> {
    std::sync::Arc::new(super::kde::LinuxDesktop::from_env())
}

/// The desktop of this PC.
#[cfg(windows)]
pub fn platform_desktop() -> std::sync::Arc<dyn Desktop> {
    std::sync::Arc::new(ChordDesktop { windows: true })
}

/// The desktop of this PC.
#[cfg(not(any(windows, target_os = "linux")))]
pub fn platform_desktop() -> std::sync::Arc<dyn Desktop> {
    std::sync::Arc::new(UnsupportedDesktop)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACTIONS: [DesktopActionKind; 5] = [
        DesktopActionKind::AllWindows,
        DesktopActionKind::ShowDesktop,
        DesktopActionKind::NextDesktop,
        DesktopActionKind::PreviousDesktop,
        DesktopActionKind::SwitchPrograms,
    ];

    #[test]
    fn windows_presses_the_keys_of_its_shortcuts() {
        assert_eq!(
            press_for(DesktopActionKind::AllWindows, true),
            Some(Press::Chord(&[Modifier::Meta], "tab"))
        );
        assert_eq!(
            press_for(DesktopActionKind::ShowDesktop, true),
            Some(Press::Chord(&[Modifier::Meta], "d"))
        );
        assert_eq!(
            press_for(DesktopActionKind::NextDesktop, true),
            Some(Press::Chord(&[Modifier::Ctrl, Modifier::Meta], "right"))
        );
        assert_eq!(
            press_for(DesktopActionKind::PreviousDesktop, true),
            Some(Press::Chord(&[Modifier::Ctrl, Modifier::Meta], "left"))
        );
        assert_eq!(
            press_for(DesktopActionKind::SwitchPrograms, true),
            Some(Press::Chord(&[Modifier::Alt], "tab"))
        );
    }

    #[test]
    fn other_desktops_use_the_usual_keys() {
        assert_eq!(
            press_for(DesktopActionKind::AllWindows, false),
            Some(Press::Modifier(Modifier::Meta))
        );
        assert_eq!(
            press_for(DesktopActionKind::ShowDesktop, false),
            Some(Press::Chord(&[Modifier::Meta], "d"))
        );
        assert_eq!(
            press_for(DesktopActionKind::NextDesktop, false),
            Some(Press::Chord(&[Modifier::Ctrl, Modifier::Alt], "right"))
        );
        assert_eq!(
            press_for(DesktopActionKind::PreviousDesktop, false),
            Some(Press::Chord(&[Modifier::Ctrl, Modifier::Alt], "left"))
        );
        assert_eq!(
            press_for(DesktopActionKind::SwitchPrograms, false),
            Some(Press::Chord(&[Modifier::Alt], "tab"))
        );
    }

    #[test]
    fn every_press_names_a_key_the_host_accepts() {
        for action in ACTIONS {
            for windows in [true, false] {
                match press_for(action, windows).expect("a press") {
                    Press::Chord(_, key) => assert!(super::super::validate_key(key), "{key}"),
                    Press::Modifier(_) => {}
                }
            }
        }
    }

    #[test]
    fn an_unspecified_action_presses_nothing_and_has_no_shortcut() {
        assert_eq!(press_for(DesktopActionKind::Unspecified, true), None);
        assert_eq!(press_for(DesktopActionKind::Unspecified, false), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn kde_knows_each_action_by_its_shortcut_name() {
        assert_eq!(kde_shortcut(DesktopActionKind::Unspecified), None);
        assert_eq!(
            kde_shortcut(DesktopActionKind::AllWindows),
            Some("Overview")
        );
        assert_eq!(
            kde_shortcut(DesktopActionKind::ShowDesktop),
            Some("Show Desktop")
        );
        assert_eq!(
            kde_shortcut(DesktopActionKind::NextDesktop),
            Some("Switch to Next Desktop")
        );
        assert_eq!(
            kde_shortcut(DesktopActionKind::PreviousDesktop),
            Some("Switch to Previous Desktop")
        );
        assert_eq!(
            kde_shortcut(DesktopActionKind::SwitchPrograms),
            Some("Walk Through Windows")
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn kde_is_recognised_in_the_desktop_list() {
        assert!(is_kde("KDE"));
        assert!(is_kde("kde"));
        assert!(is_kde("ubuntu:KDE"));
        assert!(!is_kde("GNOME"));
        assert!(!is_kde("KDEX"));
        assert!(!is_kde(""));
    }

    #[test]
    fn the_pretended_desktop_only_counts() {
        let desktop = PretendDesktop::default();
        let keys = InputController::new(std::sync::Arc::new(super::super::MockInputSink::new()));
        desktop
            .perform(DesktopActionKind::ShowDesktop, keys.clone())
            .unwrap();
        desktop
            .perform(DesktopActionKind::ShowDesktop, keys.clone())
            .unwrap();
        desktop
            .perform(DesktopActionKind::AllWindows, keys.clone())
            .unwrap();
        assert_eq!(desktop.count(DesktopActionKind::ShowDesktop), 2);
        assert_eq!(desktop.count(DesktopActionKind::AllWindows), 1);
        assert_eq!(desktop.count(DesktopActionKind::NextDesktop), 0);
        assert!(
            desktop
                .perform(DesktopActionKind::Unspecified, keys)
                .is_err()
        );
    }
}
