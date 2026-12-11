//! Companion remote control (`Purpose::Control`): bridges shell-level
//! actions from [`CompanionControl`] into UI events (`InputActionEvent`,
//! console-mode switches, top-level navigation) and sync triggers, queues
//! companions' install URLs as install requests (#199), and tells them about
//! this device's streaming host so a phone's Moonlight can stream from it.

use caskade_core::accounts::{AccountService, Permission};
use caskade_core::companion_control::{
    CompanionControl, CompanionSecondScreen, CompanionStreaming, ControlAction, InstallRefusal,
    SecondScreenAchievement, SecondScreenAchievements, SecondScreenExtras, StreamPairRefusal,
};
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

/// Lets companions hand games to their own stream client (Moonlight) and
/// pair it with this device's streaming host, when it has one.
pub fn setup_streaming(control: &CompanionControl, host: Option<caskade_streaming::StreamingHost>) {
    if let Some(host) = host {
        control.set_streaming(std::sync::Arc::new(Streaming(host)));
    }
}

/// Supplies live second-screen enrichment (achievements, and later controls,
/// cheats, and attached manuals) for the game currently running on this host (#226).
pub fn setup_second_screen(
    control: &CompanionControl,
    achievements: caskade_achievements::achievements::Achievements,
    accounts: AccountService,
) {
    control.set_second_screen(std::sync::Arc::new(SecondScreenProvider {
        achievements,
        accounts,
    }));
}

struct SecondScreenProvider {
    achievements: caskade_achievements::achievements::Achievements,
    accounts: AccountService,
}

#[async_trait::async_trait]
impl CompanionSecondScreen for SecondScreenProvider {
    async fn extras(&self, game_id: &str, _entry_id: Option<&str>) -> SecondScreenExtras {
        let mut extras = SecondScreenExtras::default();
        let active = self.accounts.active_id();
        if let Ok(sets) = self.achievements.sets(game_id, active.as_deref()).await
            && !sets.is_empty()
        {
            let mut unlocked = 0u32;
            let mut total = 0u32;
            let mut hardcore_any = false;
            let mut hardcore_unlocked = 0u32;
            let mut recent: Vec<SecondScreenAchievement> = Vec::new();
            for set in sets {
                unlocked = unlocked.saturating_add(set.unlocked);
                total = total.saturating_add(set.total);
                if let Some(hc) = set.hardcore_unlocked {
                    hardcore_any = true;
                    hardcore_unlocked = hardcore_unlocked.saturating_add(hc);
                }
                for item in set.achievements {
                    if item.state.unlocked {
                        recent.push(SecondScreenAchievement {
                            id: item.definition.id,
                            title: item.definition.name,
                            description: item.definition.description.unwrap_or_default(),
                            unlocked: item.state.unlocked,
                            hardcore: item.state.hardcore.is_some_and(|h| h.unlocked),
                            unlocked_at_ms: item.state.unlocked_at_ms,
                        });
                    }
                }
            }
            recent.sort_by_key(|a| std::cmp::Reverse(a.unlocked_at_ms));
            recent.truncate(10);
            extras.achievements = Some(SecondScreenAchievements {
                unlocked,
                total,
                hardcore_unlocked: hardcore_any.then_some(hardcore_unlocked),
                recent,
            });
        }
        extras
    }
}

/// [`CompanionStreaming`] over this device's streaming host.
struct Streaming(caskade_streaming::StreamingHost);

#[async_trait::async_trait]
impl CompanionStreaming for Streaming {
    async fn host_id(&self) -> Option<String> {
        // Asked only once it's up: an off host isn't asked over HTTP.
        if self.0.status().state != caskade_streaming::HostState::Ready {
            return None;
        }
        self.0.host_id().await
    }

    async fn pair(&self, code: &str) -> Result<(), StreamPairRefusal> {
        let code = code.trim();
        if code.len() != 4 || !code.bytes().all(|b| b.is_ascii_digit()) {
            return Err(StreamPairRefusal::InvalidCode(caskade_core::tr!(
                "The code is four digits"
            )));
        }
        if self.host_id().await.is_none() {
            return Err(StreamPairRefusal::NotHosting(caskade_core::tr!(
                "this device isn't hosting streams right now"
            )));
        }
        let requests = self
            .0
            .pair_requests()
            .await
            .map_err(|error| StreamPairRefusal::Unavailable(error.to_string()))?;
        let request = pairing_request(&requests)?;
        self.0
            .accept_pairing(&request.id, code, &request.name)
            .await
            .map_err(|error| match error {
                caskade_core::Error::Invalid(reason) => StreamPairRefusal::InvalidCode(reason),
                other => StreamPairRefusal::Unavailable(other.to_string()),
            })
    }
}

/// The one device a companion's code can be for: a code entered for the
/// wrong device fails its pairing, so with several waiting none is guessed.
fn pairing_request(
    requests: &[caskade_streaming::api::PairRequest],
) -> Result<&caskade_streaming::api::PairRequest, StreamPairRefusal> {
    match requests {
        [request] => Ok(request),
        [] => Err(StreamPairRefusal::NoRequest(caskade_core::tr!(
            "no device is waiting to pair: choose this device in Moonlight first"
        ))),
        _ => Err(StreamPairRefusal::SeveralRequests(caskade_core::tr!(
            "several devices are waiting to pair: enter the code in Settings → Streaming on this device"
        ))),
    }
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
    fn a_stream_pairing_code_goes_to_the_only_device_waiting() {
        let request = |id: &str| caskade_streaming::api::PairRequest {
            id: id.into(),
            name: format!("Phone {id}"),
            address: "192.0.2.7".into(),
        };
        assert!(matches!(
            pairing_request(&[]),
            Err(StreamPairRefusal::NoRequest(_))
        ));
        assert_eq!(pairing_request(&[request("a")]).unwrap().id, "a");
        assert!(matches!(
            pairing_request(&[request("a"), request("b")]),
            Err(StreamPairRefusal::SeveralRequests(_))
        ));
    }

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
