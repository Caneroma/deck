//! Desktop actions on Linux. On KDE the PC's own shortcut for an action is run through the
//! shortcut service on the session bus, so a shortcut the owner changed does what it says.
//! Elsewhere, and when that service is not on the bus, the keys of `desktop::press_for`.

use std::sync::Arc;
use std::sync::OnceLock;
use std::time::Duration;

use deck_protocol::DesktopActionKind;

use super::desktop::{Desktop, is_kde, kde_shortcut, press_for, press_keys};
use super::{InputController, InputError};

/// The shortcut service on the session bus.
pub const SERVICE: &str = "org.kde.kglobalaccel";
/// Where the service keeps the component of KWin's shortcuts.
pub const COMPONENT_PATH: &str = "/component/kwin";
/// The interface of that component.
pub const COMPONENT_INTERFACE: &str = "org.kde.kglobalaccel.Component";
/// The longest a shortcut call may take, the lookup included.
pub const WAIT: Duration = Duration::from_secs(1);

/// What became of one shortcut call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// The service ran the shortcut.
    Invoked,
    /// There is no shortcut service on this session bus.
    Absent,
    /// The service did not answer in time, or refused.
    Failed,
}

/// The shortcut service. Whether it is on the bus is looked up once and kept.
#[derive(Debug, Default)]
pub struct KdeShortcuts {
    present: OnceLock<bool>,
}

impl KdeShortcuts {
    /// Runs the PC's shortcut called `shortcut` (the name KDE lists it by), for at most
    /// `WAIT`. It blocks: call it off the input thread.
    pub fn invoke(&self, shortcut: &str) -> Answer {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return Answer::Failed;
        };
        runtime.block_on(async {
            match tokio::time::timeout(WAIT, self.call(shortcut)).await {
                Ok(answer) => answer,
                Err(_) => Answer::Failed,
            }
        })
    }

    async fn call(&self, shortcut: &str) -> Answer {
        let Ok(connection) = zbus::Connection::session().await else {
            return Answer::Absent;
        };
        if !self.service_present(&connection).await {
            return Answer::Absent;
        }
        let call = connection
            .call_method(
                Some(SERVICE),
                COMPONENT_PATH,
                Some(COMPONENT_INTERFACE),
                "invokeShortcut",
                &(shortcut,),
            )
            .await;
        match call {
            Ok(_) => Answer::Invoked,
            Err(_) => Answer::Failed,
        }
    }

    async fn service_present(&self, connection: &zbus::Connection) -> bool {
        if let Some(present) = self.present.get() {
            return *present;
        }
        let present = name_has_owner(connection).await.unwrap_or(false);
        let _ = self.present.set(present);
        present
    }
}

async fn name_has_owner(connection: &zbus::Connection) -> zbus::Result<bool> {
    let reply = connection
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "NameHasOwner",
            &(SERVICE,),
        )
        .await?;
    reply.body().deserialize::<bool>()
}

/// The desktop of this PC on Linux.
pub struct LinuxDesktop {
    kde: bool,
    shortcuts: Arc<KdeShortcuts>,
}

impl LinuxDesktop {
    /// Reads `XDG_CURRENT_DESKTOP` once: KDE uses its shortcuts, every other desktop the keys.
    pub fn from_env() -> Self {
        let kde = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|value| is_kde(&value));
        Self {
            kde,
            shortcuts: Arc::default(),
        }
    }
}

impl Desktop for LinuxDesktop {
    fn perform(&self, action: DesktopActionKind, keys: InputController) -> Result<(), InputError> {
        let (Some(press), Some(shortcut)) = (press_for(action, false), kde_shortcut(action)) else {
            return Err(InputError::InvalidEvent(
                "desktop action must be specified".to_string(),
            ));
        };
        if !self.kde {
            return press_keys(press, &keys);
        }
        let shortcuts = Arc::clone(&self.shortcuts);
        std::thread::Builder::new()
            .name("deck-desktop-action".to_string())
            .spawn(move || {
                if shortcuts.invoke(shortcut) == Answer::Absent {
                    let _ = press_keys(press, &keys);
                }
            })
            .map(drop)
            .map_err(|_| InputError::Backend("desktop action thread unavailable".to_string()))
    }
}

#[cfg(test)]
mod bus_tests {
    //! The shortcut service, pretended on a private bus. The tests only run where the
    //! session bus is private (a container): `packaging/verify/run-kde-desktop-check.sh`.

    use std::sync::{Arc, Mutex};

    use futures_util::StreamExt;
    use tokio::runtime::Runtime;

    use super::*;

    /// The pretended service, for as long as what is returned is held. It records the
    /// shortcut names it is asked to run.
    fn service() -> (Runtime, Arc<Mutex<Vec<String>>>) {
        let runtime = Runtime::new().expect("runtime");
        let names = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&names);
        runtime.block_on(async {
            let connection = zbus::Connection::session()
                .await
                .expect("the private session bus");
            let mut calls = zbus::MessageStream::from(&connection);
            connection
                .request_name(SERVICE)
                .await
                .expect("the name of the pretended service");
            tokio::spawn(async move {
                while let Some(Ok(call)) = calls.next().await {
                    if call.message_type() != zbus::message::Type::MethodCall {
                        continue;
                    }
                    let header = call.header();
                    let member = header.member().map(|member| member.as_str());
                    let path = header.path().map(|path| path.as_str());
                    if member != Some("invokeShortcut") || path != Some(COMPONENT_PATH) {
                        continue;
                    }
                    if let Ok((name,)) = call.body().deserialize::<(String,)>() {
                        kept.lock().unwrap().push(name);
                    }
                    let _ = connection.reply(&header, &()).await;
                }
            });
        });
        (runtime, names)
    }

    /// Before the service is on the bus the answer is `Absent`, and that is kept: the same
    /// lookup is not asked again. A new lookup finds the service and runs each KDE name.
    #[test]
    #[ignore = "needs a private session bus: packaging/verify/run-kde-desktop-check.sh"]
    fn the_shortcut_service_is_looked_up_once_and_runs_every_action() {
        let early = KdeShortcuts::default();
        assert_eq!(early.invoke("Show Desktop"), Answer::Absent);

        let (_server, names) = service();
        assert_eq!(early.invoke("Show Desktop"), Answer::Absent);

        let later = KdeShortcuts::default();
        for action in [
            DesktopActionKind::AllWindows,
            DesktopActionKind::ShowDesktop,
            DesktopActionKind::NextDesktop,
            DesktopActionKind::PreviousDesktop,
            DesktopActionKind::SwitchPrograms,
        ] {
            let name = kde_shortcut(action).expect("a KDE name");
            assert_eq!(later.invoke(name), Answer::Invoked, "{name}");
        }
        assert_eq!(
            names.lock().unwrap().as_slice(),
            [
                "Overview",
                "Show Desktop",
                "Switch to Next Desktop",
                "Switch to Previous Desktop",
                "Walk Through Windows"
            ]
        );
    }
}
