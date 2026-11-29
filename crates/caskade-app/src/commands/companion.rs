//! Companion remote control (`Purpose::Control`): bridges shell-level
//! actions from [`CompanionControl`] into UI events (`InputActionEvent`,
//! console-mode switches, top-level navigation) and sync triggers, and
//! queues companions' install URLs as install requests (#199).

use caskade_core::accounts::{AccountService, Permission};
use caskade_core::companion_control::{CompanionControl, ControlAction, InstallRefusal};
use caskade_core::sync::SyncService;
use caskade_input::{Action, GlyphFamily, InputAction, Source};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::commands::input::InputActionEvent;
use crate::commands::install_requests::{InstallRequests, validate};
use crate::events::{Event, Events};

/// A paired companion asked to switch between desktop and console mode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanionConsoleRequested {
    pub enabled: bool,
}

/// A paired companion asked to open a top-level view (`/`, `/library`, …).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanionViewRequested {
    pub route: String,
}

/// Parses a `caskade-input` wire action name (`nav.up`, `details`, `guide`, …).
pub(crate) fn parse_pad_action(wire: &str) -> Option<Action> {
    serde_json::from_value(serde_json::Value::String(wire.to_owned())).ok()
}

/// Hands companion shell actions to the UI and sync service.
pub fn setup(events: Events, control: &CompanionControl, sync: SyncService) {
    control.on_action(move |action| match action {
        ControlAction::SetConsoleMode { enabled } => {
            events.send(Event::CompanionConsoleRequested(
                CompanionConsoleRequested { enabled },
            ));
        }
        ControlAction::OpenView { route } => {
            events.send(Event::CompanionViewRequested(CompanionViewRequested {
                route,
            }));
        }
        ControlAction::PadAction { action } => {
            if let Some(parsed) = parse_pad_action(&action) {
                events.send(Event::InputActionEvent(InputActionEvent(InputAction {
                    action: parsed,
                    source: Source::Pad,
                    repeat: false,
                    glyphs: GlyphFamily::Generic,
                })));
            }
        }
        ControlAction::SyncNow { device_id } => {
            sync.sync_now(&device_id);
        }
    });
}

/// Lets paired companions ask for installs from a URL: each one becomes an
/// install request the user here confirms. Without `requests`, companions
/// are told this device doesn't take them.
pub fn setup_install_requests(
    events: Events,
    control: &CompanionControl,
    requests: Option<InstallRequests>,
    accounts: AccountService,
) {
    let Some(requests) = requests else {
        return;
    };
    control.on_install_request(move |url| {
        let (events, requests, accounts) = (events.clone(), requests.clone(), accounts.clone());
        Box::pin(async move { request_install(&events, &requests, Some(&accounts), url).await })
    });
}

/// The web URL a companion's `url` names: an HTTP(S) URL, a magnet link, or
/// the one a `caskade://install?url=` link wraps. Local paths, `file:` URLs
/// and `?path=` links are refused: a phone mustn't name files here.
pub(crate) fn companion_install_input(url: &str) -> Result<String, String> {
    let invalid = || {
        caskade_core::tr!(
            "a companion can send an HTTP(S) URL, a magnet link or a caskade://install?url= link"
        )
    };
    let url = url.trim();
    let parsed = Url::parse(url).map_err(|_| invalid())?;
    let input = if parsed.scheme() == crate::deep_link::SCHEME {
        crate::deep_link::install_input(&parsed)?
    } else {
        url.to_owned()
    };
    // A `?path=` link unwraps to a path: checked again, not trusted.
    match Url::parse(&input) {
        Ok(inner) if matches!(inner.scheme(), "http" | "https" | "magnet") => Ok(input),
        _ => Err(invalid()),
    }
}

/// Queues the install a companion asked for from `url` for confirmation
/// and tells the UI; nothing is resolved or downloaded until the user here
/// confirms it. The request's id, or why not; the URL is never logged.
pub(crate) async fn request_install(
    events: &Events,
    requests: &InstallRequests,
    accounts: Option<&AccountService>,
    url: String,
) -> Result<String, InstallRefusal> {
    let input = companion_install_input(&url).map_err(InstallRefusal::InvalidUrl)?;
    let input = validate(input)
        .map(|(_, value)| value)
        .map_err(|error| InstallRefusal::InvalidUrl(error.summary))?;
    crate::permissions::require(accounts, Permission::Install)
        .map_err(InstallRefusal::Forbidden)?;
    let request = requests
        .request_and_emit(events, input)
        .await
        .map_err(|error| InstallRefusal::Unavailable(error.summary))?;
    tracing::info!(
        request_id = %request.request_id,
        "a companion's install request awaits confirmation"
    );
    Ok(request.request_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_allowed_wire_pad_action_parses_into_caskade_input_action() {
        for wire in caskade_sync::control::ALLOWED_PAD_ACTIONS {
            assert!(
                parse_pad_action(wire).is_some(),
                "wire action {wire} should parse into caskade_input::Action"
            );
        }
        assert!(parse_pad_action("unknown").is_none());
    }

    /// What reached the UI.
    #[derive(Clone, Default)]
    struct Sink(std::sync::Arc<std::sync::Mutex<Vec<Event>>>);

    impl crate::events::Emit for Sink {
        fn emit(&self, event: Event) -> Result<(), String> {
            self.0.lock().unwrap().push(event);
            Ok(())
        }
    }

    const MAGNET: &str = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn a_companion_names_web_links_only() {
        for (url, expected) in [
            (
                "https://example.invalid/game.zip?t=1",
                "https://example.invalid/game.zip?t=1",
            ),
            (
                "http://example.invalid/game.zip",
                "http://example.invalid/game.zip",
            ),
            (MAGNET, MAGNET),
            (
                "caskade://install?url=https%3A%2F%2Fexample.invalid%2Fgame.zip",
                "https://example.invalid/game.zip",
            ),
            (
                "caskade://install?url=magnet%3A%3Fxt%3Durn%3Abtih%3A0123456789abcdef0123456789abcdef01234567",
                MAGNET,
            ),
        ] {
            assert_eq!(companion_install_input(url).unwrap(), expected, "{url}");
        }
        for bad in [
            "file:///etc/passwd",
            "caskade://install?path=%2Fhome%2Fme%2Fgame.exe",
            "caskade:install?path=/tmp/game",
            "caskade://install?path=C%3A%5Cgames%5Cgame.exe",
            "caskade://install?url=file%3A%2F%2F%2Fetc%2Fpasswd",
            "/tmp/game.zip",
            r"C:\games\game.zip",
            r"\\host\share\game.exe",
            "javascript:alert(1)",
            "ftp://example.invalid/game.zip",
            "caskade://share?x=1",
            "",
        ] {
            assert!(companion_install_input(bad).is_err(), "{bad}");
        }
    }

    /// Accepted URLs become install requests the user here confirms, and
    /// the UI hears of each; refused ones queue nothing.
    #[test]
    fn companion_install_requests_wait_for_confirmation() {
        use caskade_core::accounts::{
            AccountAccess, AccountRole, DEFAULT_AVATAR, NewAccount, Permissions,
        };
        crate::runtime::block_on(async {
            let store = caskade_core::db::LibraryStore::in_memory().await.unwrap();
            // The library's lone admin, signed in: it may install.
            let accounts = AccountService::open(store, caskade_core::bus::Bus::default())
                .await
                .unwrap();
            let requests = InstallRequests::default();
            let sink = Sink::default();
            let events = Events::new(sink.clone());

            let mut ids = Vec::new();
            for url in [
                "https://example.invalid/game.zip",
                "caskade://install?url=https%3A%2F%2Fexample.invalid%2Fother.zip",
                MAGNET,
            ] {
                ids.push(
                    request_install(&events, &requests, Some(&accounts), url.into())
                        .await
                        .unwrap(),
                );
            }
            let pending = requests.pending();
            assert_eq!(pending.len(), 3);
            for id in &ids {
                assert!(pending.iter().any(|request| &request.request_id == id));
            }
            assert!(
                pending
                    .iter()
                    .any(|request| request.value == "https://example.invalid/other.zip")
            );
            assert_eq!(
                sink.0
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|event| matches!(event, Event::InstallRequested(_)))
                    .count(),
                3
            );

            for bad in [
                "file:///etc/passwd",
                "caskade://install?path=%2Ftmp%2Fgame",
                "https://user:secret@example.invalid/game.zip",
                "magnet:?dn=no-hash",
            ] {
                let refusal = request_install(&events, &requests, Some(&accounts), bad.into())
                    .await
                    .unwrap_err();
                assert!(matches!(refusal, InstallRefusal::InvalidUrl(_)), "{bad}");
            }

            // A standard account that may not install.
            let admin = accounts.signed_in().unwrap();
            accounts
                .set_pin(&admin.id, Some("2468".into()))
                .await
                .unwrap();
            let kid = accounts
                .create(NewAccount {
                    name: "Kid".into(),
                    avatar: DEFAULT_AVATAR.into(),
                    access: AccountAccess {
                        role: AccountRole::Standard,
                        permissions: Permissions {
                            settings: Vec::new(),
                            install: false,
                        },
                        max_age: None,
                        unrated_needs_pin: false,
                    },
                    pin: None,
                })
                .await
                .unwrap();
            accounts.sign_in(&kid.id, None).await.unwrap();
            let refusal = request_install(
                &events,
                &requests,
                Some(&accounts),
                "https://example.invalid/kid.zip".into(),
            )
            .await
            .unwrap_err();
            assert!(matches!(refusal, InstallRefusal::Forbidden(_)));
            assert_eq!(requests.pending().len(), 3, "nothing more is queued");
            assert_eq!(sink.0.lock().unwrap().len(), 3);
        });
    }
}
