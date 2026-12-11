//! Companion remote control over `caskade/sync/1` (`Purpose::Control`).
//!
//! A paired companion app (iOS/Android `caskade-app`) opens a `control`
//! session presenting its paired grant. Only paired devices are admitted by
//! `Devices`'s gate; unauthorised peers get the same refusal as any other
//! purpose.
//!
//! Once admitted, the session stays open as a bidirectional line-framed JSON
//! stream:
//! - The host immediately sends an [`InstanceState`] snapshot and pushes fresh
//!   snapshots whenever the running game, active account, or console mode
//!   changes on the bus.
//! - The companion sends [`CompanionCommand`] frames to list library summaries,
//!   toggle favourites, start or stop games, switch console mode, send
//!   normalised pad actions, navigate top-level views, request a sync, or ask
//!   for an install from a URL (queued for the host's user to confirm).
//! - While this device hosts streams, the state carries the host's streaming
//!   id and each listed game its app name there, so a phone can hand a game
//!   to its own stream client (Moonlight), and `PairStream` enters the code
//!   that client shows while it pairs with the host.
//! - Mutating control commands honour `core.sync.remotePlay` and the signed-in
//!   account, and launches go through [`RemotePlay::request_local`] so age
//!   limits, admin PINs, and save checks still run on the host.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;

use async_trait::async_trait;
use caskade_sync::control::{
    CompanionCommand, CompanionEvent, CompanionGame, CompanionGameStatus, InstanceState,
    MAX_COMMAND_BYTES, MAX_GAMES_PAGE, PowerAction as WirePowerAction,
    PowerCapabilities as WirePowerCapabilities, SecondScreenControls, SecondScreenManual,
    SecondScreenState, is_valid_pad_action, normalize_route, result_code,
};
use caskade_sync::{Session, Sessions};

use crate::accounts::{AccountService, Permission};
use crate::bus::{Bus, Event as BusEvent};
use crate::db::LibraryStore;
use crate::devices::Devices;
use crate::launch::LaunchService;
use crate::model::{GameFilter, GameSort, ListGames};
use crate::power::{PowerAction, PowerCapabilities, PowerControl};
use crate::remote_play::{PlayOutcome, RemotePlay};
use crate::settings::{ConsoleSettings, SettingsService};
use crate::sync::policy::SyncSettings;

/// How long a running game gets to exit cleanly before forced stop.
const STOP_GRACE: Duration = Duration::from_secs(5);

/// Maximum character count included for a game's summary in a companion page.
const MAX_DESCRIPTION_CHARS: usize = 240;

/// Shell-level action requested by a connected companion device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlAction {
    /// Switch the window between desktop and fullscreen console mode.
    SetConsoleMode { enabled: bool },
    /// Inject a validated `caskade-input` wire action (`nav.up`, `confirm`, …).
    PadAction { action: String },
    /// Navigate the window to a validated top-level route (`/`, `/library`, …).
    OpenView { route: String },
    /// Request an immediate library sync with `device_id`.
    SyncNow { device_id: String },
}

/// Why the application layer didn't queue a companion's install request.
/// Each text is for people and never names the URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallRefusal {
    /// Not an HTTP(S) URL, a magnet link or a `caskade://install?url=` link.
    InvalidUrl(String),
    /// The active account may not install.
    Forbidden(String),
    /// The install-request queue refused it.
    Unavailable(String),
}

/// Queues a companion's install URL for confirmation: the request's id, or
/// why not.
pub type InstallFuture = Pin<Box<dyn Future<Output = Result<String, InstallRefusal>> + Send>>;

/// Why the streaming host didn't take a companion's pairing code. Each text
/// is for people.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamPairRefusal {
    /// This device isn't hosting streams, or the host isn't answering.
    NotHosting(String),
    /// No device is waiting to pair.
    NoRequest(String),
    /// Several devices are waiting, so which one the code is for is unknown.
    SeveralRequests(String),
    /// The code isn't four digits.
    InvalidCode(String),
    /// The host refused or failed.
    Unavailable(String),
}

/// This device's streaming host as companions see it, supplied by the
/// application layer (`caskade-streaming` sits above this crate).
#[async_trait]
pub trait CompanionStreaming: Send + Sync {
    /// The id stream clients know the host by while it hosts and answers.
    async fn host_id(&self) -> Option<String>;
    /// Enters `code` for the one device waiting to pair with the host.
    async fn pair(&self, code: &str) -> Result<(), StreamPairRefusal>;
}

pub use caskade_sync::control::{SecondScreenAchievement, SecondScreenAchievements};

/// Optional enrichment supplied by the application layer (controls, active
/// cheats, achievements, attached manuals) for the companion second screen (#226).
#[derive(Debug, Clone, Default)]
pub struct SecondScreenExtras {
    pub controls: Option<SecondScreenControls>,
    pub active_cheats: Vec<String>,
    pub achievements: Option<SecondScreenAchievements>,
    pub manuals: Vec<SecondScreenManual>,
}

/// Supplies live second-screen enrichment for a running game from subsystems
/// above `caskade-core` (e.g. achievements, plugin manuals).
#[async_trait]
pub trait CompanionSecondScreen: Send + Sync {
    async fn extras(&self, game_id: &str, entry_id: Option<&str>) -> SecondScreenExtras;
}

type ActionHandler = Arc<dyn Fn(ControlAction) + Send + Sync>;
type ConsoleReader = Arc<dyn Fn() -> bool + Send + Sync>;
type InstallHandler = Arc<dyn Fn(String) -> InstallFuture + Send + Sync>;

/// Companion control sessions over `devices`' endpoint. Cheap to clone.
#[derive(Clone)]
pub struct CompanionControl {
    inner: Arc<Inner>,
}

struct Inner {
    store: LibraryStore,
    devices: Devices,
    accounts: AccountService,
    launch: LaunchService,
    remote_play: RemotePlay,
    bus: Bus,
    settings: OnceLock<SettingsService>,
    power: OnceLock<PowerControl>,
    handler: OnceLock<ActionHandler>,
    console_state: OnceLock<ConsoleReader>,
    install: OnceLock<InstallHandler>,
    streaming: OnceLock<Arc<dyn CompanionStreaming>>,
    second_screen: OnceLock<Arc<dyn CompanionSecondScreen>>,
}

impl CompanionControl {
    /// Registers a `Purpose::Control` session handler on `devices`.
    pub fn new(
        store: LibraryStore,
        devices: Devices,
        accounts: AccountService,
        launch: LaunchService,
        remote_play: RemotePlay,
        bus: Bus,
    ) -> Self {
        let service = Self {
            inner: Arc::new(Inner {
                store,
                devices: devices.clone(),
                accounts,
                launch,
                remote_play,
                bus,
                settings: OnceLock::new(),
                power: OnceLock::new(),
                handler: OnceLock::new(),
                console_state: OnceLock::new(),
                install: OnceLock::new(),
                streaming: OnceLock::new(),
                second_screen: OnceLock::new(),
            }),
        };
        devices.set_control_handler(Arc::new(Serve(Arc::downgrade(&service.inner))));
        service
    }

    /// Reads `core.sync.remotePlay`, `core.sync.remotePower` and `core.console` from `settings`.
    pub fn set_settings(&self, settings: SettingsService) {
        let _ = self.inner.settings.set(settings);
    }

    /// Supplies host OS power controls for opt-in `PowerAction` requests (#198).
    pub fn set_power(&self, power: PowerControl) {
        let _ = self.inner.power.set(power);
    }

    /// Supplies live console-mode state from the shell; falls back to
    /// `core.console.active` when unset.
    pub fn set_console_reader(&self, reader: impl Fn() -> bool + Send + Sync + 'static) {
        let _ = self.inner.console_state.set(Arc::new(reader));
    }

    /// Receives shell-level actions (`SetConsoleMode`, `PadAction`,
    /// `OpenView`, `SyncNow`).
    pub fn on_action(&self, handler: impl Fn(ControlAction) + Send + Sync + 'static) {
        let _ = self.inner.handler.set(Arc::new(handler));
    }

    /// Queues `RequestInstall` URLs through the application layer's
    /// user-confirmed install requests; without it, companions can't ask.
    pub fn on_install_request(
        &self,
        handler: impl Fn(String) -> InstallFuture + Send + Sync + 'static,
    ) {
        let _ = self.inner.install.set(Arc::new(handler));
    }

    /// Lets companions hand games to their stream client and pair it with
    /// this device's streaming host; without it, games carry no stream app.
    pub fn set_streaming(&self, streaming: Arc<dyn CompanionStreaming>) {
        let _ = self.inner.streaming.set(streaming);
    }

    /// Supplies live second-screen extras (controls, cheats, achievements,
    /// manuals) while a game runs on this host (#226).
    pub fn set_second_screen(&self, provider: Arc<dyn CompanionSecondScreen>) {
        let _ = self.inner.second_screen.set(provider);
    }

    /// The streaming host's id while it hosts and answers.
    async fn stream_host_id(&self) -> Option<String> {
        self.inner.streaming.get()?.host_id().await
    }

    /// Why a `PairStream` can't be taken now, before the host is asked: a
    /// result code and the reason for people.
    async fn stream_pairing_refusal(&self) -> Option<(&'static str, String)> {
        if self.inner.streaming.get().is_none() {
            return Some((
                result_code::NOT_HOSTING,
                crate::tr!("this device doesn't host streams"),
            ));
        }
        if !self.remote_allowed().await {
            return Some((
                result_code::DISABLED,
                crate::tr!("this device doesn't take remote control requests"),
            ));
        }
        if let Err(error) = self.inner.accounts.require(Permission::Admin) {
            return Some((result_code::FORBIDDEN, error.to_string()));
        }
        None
    }

    async fn pair_stream(&self, code: String) -> CompanionEvent {
        if let Some((code, reason)) = self.stream_pairing_refusal().await {
            return CompanionEvent::refused(code, reason);
        }
        let Some(streaming) = self.inner.streaming.get() else {
            return CompanionEvent::failed(crate::tr!("this device doesn't host streams"));
        };
        match streaming.pair(&code).await {
            Ok(()) => CompanionEvent::done(),
            Err(StreamPairRefusal::NotHosting(reason)) => {
                CompanionEvent::refused(result_code::NOT_HOSTING, reason)
            }
            Err(StreamPairRefusal::NoRequest(reason)) => {
                CompanionEvent::refused(result_code::NO_PAIR_REQUEST, reason)
            }
            Err(StreamPairRefusal::SeveralRequests(reason)) => {
                CompanionEvent::refused(result_code::SEVERAL_PAIR_REQUESTS, reason)
            }
            Err(StreamPairRefusal::InvalidCode(reason)) => {
                CompanionEvent::refused(result_code::INVALID_CODE, reason)
            }
            Err(StreamPairRefusal::Unavailable(reason)) => {
                CompanionEvent::refused(result_code::UNAVAILABLE, reason)
            }
        }
    }

    /// What queues a `RequestInstall` now, or why it can't be taken: a
    /// result code and the reason for people.
    async fn install_handler(&self) -> Result<&InstallHandler, (&'static str, String)> {
        let Some(install) = self.inner.install.get() else {
            return Err((
                result_code::DISABLED,
                crate::tr!("this device doesn't take remote install requests"),
            ));
        };
        if !self.remote_allowed().await {
            return Err((
                result_code::DISABLED,
                crate::tr!("this device doesn't take remote control requests"),
            ));
        }
        if let Err(error) = self.inner.accounts.require(Permission::Install) {
            return Err((result_code::FORBIDDEN, error.to_string()));
        }
        Ok(install)
    }

    async fn request_install(&self, url: String) -> CompanionEvent {
        let install = match self.install_handler().await {
            Ok(install) => install,
            Err((code, reason)) => return CompanionEvent::refused(code, reason),
        };
        // The URL may carry download tokens: it's never logged.
        match install(url).await {
            Ok(request_id) => CompanionEvent::CommandResult {
                ok: true,
                message: None,
                code: None,
                request_id: Some(request_id),
            },
            Err(InstallRefusal::InvalidUrl(reason)) => {
                CompanionEvent::refused(result_code::INVALID_URL, reason)
            }
            Err(InstallRefusal::Forbidden(reason)) => {
                CompanionEvent::refused(result_code::FORBIDDEN, reason)
            }
            Err(InstallRefusal::Unavailable(reason)) => {
                CompanionEvent::refused(result_code::UNAVAILABLE, reason)
            }
        }
    }

    async fn remote_allowed(&self) -> bool {
        SyncSettings::read(self.inner.settings.get())
            .await
            .remote_play
    }

    async fn remote_power_allowed(&self) -> bool {
        SyncSettings::read(self.inner.settings.get())
            .await
            .remote_power
    }

    async fn remote_power_capabilities(&self) -> WirePowerCapabilities {
        if !self.remote_power_allowed().await || self.inner.accounts.active_id().is_none() {
            return WirePowerCapabilities::default();
        }
        let Some(power) = self.inner.power.get() else {
            return WirePowerCapabilities::default();
        };
        to_wire_capabilities(power.capabilities().await)
    }

    async fn snapshot_state(&self) -> InstanceState {
        let device_name = self.inner.devices.status().await.this_device.name;
        let active_account = self
            .inner
            .accounts
            .active()
            .await
            .ok()
            .flatten()
            .map(|account| account.name);
        let console_mode = if let Some(reader) = self.inner.console_state.get() {
            reader()
        } else if let Some(settings) = self.inner.settings.get() {
            settings
                .read_or_default::<ConsoleSettings>("core.console")
                .await
                .active
        } else {
            false
        };
        let running = self
            .inner
            .launch
            .running_sessions()
            .await
            .ok()
            .and_then(|mut sessions| {
                if sessions.is_empty() {
                    None
                } else {
                    Some(sessions.remove(0))
                }
            });
        let (running_game_id, running_game_title, running_session_id, second_screen) = match running
        {
            Some(ticket) => {
                let details = self
                    .inner
                    .store
                    .get_game(&ticket.game_id)
                    .await
                    .ok()
                    .flatten();
                let title = details.as_ref().map(|d| d.game.title.clone());
                let platform = details
                    .as_ref()
                    .and_then(|d| d.game.platforms.first().cloned());
                let started_at_ms = self
                    .inner
                    .store
                    .get_session(&ticket.session_id)
                    .await
                    .ok()
                    .flatten()
                    .map(|session| session.started_at_ms);
                let notes = match self.inner.accounts.active_id() {
                    Some(account_id) => self
                        .inner
                        .store
                        .get_game_note(&account_id, &ticket.game_id)
                        .await
                        .ok()
                        .flatten()
                        .map(|note| note.body)
                        .unwrap_or_default(),
                    None => String::new(),
                };
                let extras = match self.inner.second_screen.get() {
                    Some(provider) => {
                        provider
                            .extras(&ticket.game_id, Some(&ticket.entry_id))
                            .await
                    }
                    None => SecondScreenExtras::default(),
                };
                let controls = match extras.controls {
                    Some(c) => Some(c),
                    None => self
                        .inner
                        .store
                        .get_game_controls(&ticket.game_id)
                        .await
                        .ok()
                        .flatten()
                        .map(|c| caskade_sync::control::SecondScreenControls {
                            layout: Some(c.layout.as_str().to_owned()),
                            buttons: c
                                .buttons
                                .into_iter()
                                .map(|b| caskade_sync::control::SecondScreenButton {
                                    button: b.button,
                                    label: b.label,
                                })
                                .collect(),
                            combos: c
                                .combos
                                .into_iter()
                                .map(|combo| caskade_sync::control::SecondScreenCombo {
                                    sequence: combo.sequence,
                                    description: combo.description,
                                })
                                .collect(),
                        }),
                };
                let active_cheats = if !extras.active_cheats.is_empty() {
                    extras.active_cheats
                } else {
                    self.inner
                        .store
                        .get_game_cheats(&ticket.game_id)
                        .await
                        .ok()
                        .flatten()
                        .map(|c| c.enabled_names())
                        .unwrap_or_default()
                };
                let ss = SecondScreenState {
                    game_id: ticket.game_id.clone(),
                    title: title.clone().unwrap_or_else(|| ticket.game_id.clone()),
                    platform,
                    started_at_ms,
                    notes,
                    controls,
                    active_cheats,
                    achievements: extras.achievements,
                    manuals: extras.manuals,
                };
                (
                    Some(ticket.game_id),
                    title,
                    Some(ticket.session_id),
                    Some(Box::new(ss)),
                )
            }
            None => (None, None, None, None),
        };
        let wol_macs = tokio::task::spawn_blocking(crate::remote_play::local_macs)
            .await
            .unwrap_or_default();
        let power_capabilities = self.remote_power_capabilities().await;
        let can_request_install = self.install_handler().await.is_ok();
        let stream_host_id = self.stream_host_id().await;
        let can_pair_stream =
            stream_host_id.is_some() && self.stream_pairing_refusal().await.is_none();
        InstanceState {
            device_name,
            active_account,
            console_mode,
            running_game_id,
            running_game_title,
            running_session_id,
            wol_macs,
            power_capabilities,
            can_request_install,
            stream_host_id,
            can_pair_stream,
            second_screen,
        }
    }

    async fn list_games(&self, offset: u32, limit: u32) -> CompanionEvent {
        let bounded_limit = if limit == 0 {
            50
        } else {
            limit.min(MAX_GAMES_PAGE)
        };
        let query = ListGames {
            query: None,
            filter: GameFilter::All,
            local_only: false,
            platform: None,
            sort: GameSort::Recent,
            offset,
            limit: bounded_limit,
        };
        let active = self.inner.accounts.active_id();
        // The games the streaming host offers: the active account's installed
        // games with something playable, published under their titles.
        let streamable = match self.stream_host_id().await {
            Some(_) => self.inner.store.playable_game_ids().await.ok(),
            None => None,
        };
        match self
            .inner
            .store
            .list_games_for_account(&query, active.as_deref())
            .await
        {
            Ok(page) => {
                let games = page
                    .items
                    .into_iter()
                    .map(|summary| {
                        let platform = summary
                            .platforms
                            .first()
                            .cloned()
                            .unwrap_or_else(|| "PC".to_owned());
                        let status = if summary.installed {
                            CompanionGameStatus::Installed
                        } else {
                            CompanionGameStatus::Available
                        };
                        let description =
                            truncate_chars(&summary.description, MAX_DESCRIPTION_CHARS);
                        let stream_app = streamable
                            .as_ref()
                            .filter(|playable| summary.installed && playable.contains(&summary.id))
                            .map(|_| summary.title.clone());
                        CompanionGame {
                            id: summary.id,
                            title: summary.title,
                            platform,
                            source: String::new(),
                            status,
                            playtime_ms: summary.playtime_ms,
                            favorite: summary.favorite,
                            last_played_at_ms: summary.last_played_at_ms,
                            release_date: summary.release_date,
                            genres: summary.genres,
                            description,
                            stream_app,
                        }
                    })
                    .collect();
                CompanionEvent::Games {
                    games,
                    total: page.total,
                }
            }
            Err(_) => CompanionEvent::failed(crate::tr!("couldn't read the library")),
        }
    }

    async fn handle_command(&self, peer: &str, command: CompanionCommand) -> CompanionEvent {
        match command {
            CompanionCommand::GetState => CompanionEvent::State(self.snapshot_state().await),
            CompanionCommand::ListGames { offset, limit } => self.list_games(offset, limit).await,
            CompanionCommand::SyncNow => {
                if let Some(handler) = self.inner.handler.get() {
                    handler(ControlAction::SyncNow {
                        device_id: peer.to_owned(),
                    });
                    CompanionEvent::done()
                } else {
                    CompanionEvent::failed(crate::tr!("sync isn't ready on this device yet"))
                }
            }
            CompanionCommand::ToggleFavourite { game_id } => {
                if let Some(reason) = self.check_control_and_account().await {
                    return CompanionEvent::failed(reason);
                }
                let Ok(Some(details)) = self.inner.store.get_game(&game_id).await else {
                    return CompanionEvent::failed(crate::tr!(
                        "that game isn't in this device's library"
                    ));
                };
                let next = !details.game.favorite;
                match self.inner.store.set_game_favorite(&game_id, next).await {
                    Ok(_) => {
                        self.inner
                            .bus
                            .emit(BusEvent::LibraryGameUpdated { game_id });
                        CompanionEvent::done()
                    }
                    Err(_) => CompanionEvent::failed(crate::tr!("couldn't update that game")),
                }
            }
            CompanionCommand::LaunchGame { game_id } => {
                if let Some(reason) = self.check_control_and_account().await {
                    return CompanionEvent::failed(reason);
                }
                let local_id = match self.inner.store.get_game(&game_id).await {
                    Ok(Some(_)) => Some(game_id),
                    _ => self
                        .inner
                        .store
                        .sync_mapped_game(peer, &game_id)
                        .await
                        .ok()
                        .flatten(),
                };
                let Some(local_id) = local_id else {
                    return CompanionEvent::failed(crate::tr!(
                        "that game isn't in this device's library"
                    ));
                };
                match self.inner.remote_play.request_local(peer, &local_id).await {
                    PlayOutcome::Started => CompanionEvent::done(),
                    PlayOutcome::NotStarted(reason) => CompanionEvent::failed(reason),
                }
            }
            CompanionCommand::StopGame { game_id } => {
                if let Some(reason) = self.check_control_and_account().await {
                    return CompanionEvent::failed(reason);
                }
                let running = self
                    .inner
                    .launch
                    .running_sessions()
                    .await
                    .unwrap_or_default();
                let target = match game_id.as_deref() {
                    Some(id) => running.into_iter().find(|ticket| ticket.game_id == id),
                    None => running.into_iter().next(),
                };
                let Some(ticket) = target else {
                    return CompanionEvent::failed(crate::tr!("no matching game is running"));
                };
                match self.inner.launch.stop(&ticket.session_id, STOP_GRACE).await {
                    Ok(_) => CompanionEvent::done(),
                    Err(_) => CompanionEvent::failed(crate::tr!("couldn't stop the running game")),
                }
            }
            CompanionCommand::SetConsoleMode { enabled } => {
                if !self.remote_allowed().await {
                    return CompanionEvent::failed(crate::tr!(
                        "this device doesn't take remote control requests"
                    ));
                }
                if let Some(handler) = self.inner.handler.get() {
                    handler(ControlAction::SetConsoleMode { enabled });
                    CompanionEvent::done()
                } else {
                    CompanionEvent::failed(crate::tr!(
                        "this device doesn't take remote control requests"
                    ))
                }
            }
            CompanionCommand::PadAction { action } => {
                if !self.remote_allowed().await {
                    return CompanionEvent::failed(crate::tr!(
                        "this device doesn't take remote control requests"
                    ));
                }
                if !is_valid_pad_action(&action) {
                    return CompanionEvent::failed(crate::tr!("unknown remote action"));
                }
                if let Some(handler) = self.inner.handler.get() {
                    handler(ControlAction::PadAction { action });
                    CompanionEvent::done()
                } else {
                    CompanionEvent::failed(crate::tr!(
                        "this device doesn't take remote control requests"
                    ))
                }
            }
            CompanionCommand::OpenView { route } => {
                if !self.remote_allowed().await {
                    return CompanionEvent::failed(crate::tr!(
                        "this device doesn't take remote control requests"
                    ));
                }
                let Some(normalized) = normalize_route(&route) else {
                    return CompanionEvent::failed(crate::tr!(
                        "that view can't be opened remotely"
                    ));
                };
                if let Some(handler) = self.inner.handler.get() {
                    handler(ControlAction::OpenView {
                        route: normalized.to_owned(),
                    });
                    CompanionEvent::done()
                } else {
                    CompanionEvent::failed(crate::tr!(
                        "this device doesn't take remote control requests"
                    ))
                }
            }
            CompanionCommand::PowerAction { action } => {
                if !self.remote_power_allowed().await {
                    return CompanionEvent::failed(crate::tr!(
                        "Remote power controls are turned off on this device."
                    ));
                }
                if self.inner.accounts.active_id().is_none() {
                    return CompanionEvent::failed(crate::tr!(
                        "no account is signed in on this device"
                    ));
                }
                let Some(power) = self.inner.power.get() else {
                    return CompanionEvent::failed(crate::tr!(
                        "Power controls aren't available on this device."
                    ));
                };
                match power.perform(from_wire_action(action)).await {
                    Ok(()) => CompanionEvent::done(),
                    Err(error) => CompanionEvent::failed(error.to_string()),
                }
            }
            CompanionCommand::RequestInstall { url } => self.request_install(url).await,
            CompanionCommand::PairStream { code } => self.pair_stream(code).await,
            CompanionCommand::UpdateGameNotes { game_id, notes } => {
                if !self.remote_allowed().await {
                    return CompanionEvent::refused(
                        result_code::DISABLED,
                        crate::tr!("this device doesn't take remote control requests"),
                    );
                }
                let Some(account_id) = self.inner.accounts.active_id() else {
                    return CompanionEvent::refused(
                        result_code::FORBIDDEN,
                        crate::tr!("no account is signed in on this device"),
                    );
                };
                let local_id = match self.inner.store.get_game(&game_id).await {
                    Ok(Some(_)) => Some(game_id),
                    _ => self
                        .inner
                        .store
                        .sync_mapped_game(peer, &game_id)
                        .await
                        .ok()
                        .flatten(),
                };
                let Some(local_id) = local_id else {
                    return CompanionEvent::refused(
                        result_code::INVALID_NOTES,
                        crate::tr!("that game isn't in this device's library"),
                    );
                };
                match self
                    .inner
                    .store
                    .set_game_note(&account_id, &local_id, &notes)
                    .await
                {
                    Ok(_) => {
                        self.inner
                            .bus
                            .emit(BusEvent::LibraryGameUpdated { game_id: local_id });
                        CompanionEvent::done()
                    }
                    Err(crate::Error::Invalid(reason)) => {
                        CompanionEvent::refused(result_code::INVALID_NOTES, reason)
                    }
                    Err(_) => CompanionEvent::failed(crate::tr!("couldn't save notes")),
                }
            }
        }
    }

    async fn check_control_and_account(&self) -> Option<String> {
        if !self.remote_allowed().await {
            return Some(crate::tr!(
                "this device doesn't take remote control requests"
            ));
        }
        if self.inner.accounts.active_id().is_none() {
            return Some(crate::tr!("no account is signed in on this device"));
        }
        None
    }

    async fn serve(&self, mut session: Session) {
        let peer = session.peer().to_string();
        let mut bus = self.inner.bus.stream();
        // Push the initial state snapshot right after admission.
        let initial = CompanionEvent::State(self.snapshot_state().await);
        if session.writer().write(&initial).await.is_err() {
            session.end().await;
            return;
        }

        loop {
            let (writer, reader) = session.split();
            let event = tokio::select! {
                incoming = reader.read::<CompanionCommand>(MAX_COMMAND_BYTES) => match incoming {
                    Ok(command) => self.handle_command(&peer, command).await,
                    Err(_) => break,
                },
                bus_event = bus.recv() => match bus_event {
                    Ok(
                        BusEvent::GameStarted(_)
                        | BusEvent::GameExited(_)
                        | BusEvent::AccountChanged { .. }
                        | BusEvent::AchievementsChanged { .. }
                    ) => CompanionEvent::State(self.snapshot_state().await),
                    Ok(BusEvent::LibraryGameUpdated { game_id }) => {
                        let running_match = self
                            .inner
                            .launch
                            .running_sessions()
                            .await
                            .ok()
                            .is_some_and(|sessions| {
                                sessions.iter().any(|s| s.game_id == game_id)
                            });
                        if running_match {
                            CompanionEvent::State(self.snapshot_state().await)
                        } else {
                            continue;
                        }
                    }
                    Ok(BusEvent::SettingsChanged { namespace, .. })
                        if matches!(
                            namespace.as_str(),
                            "core.console" | "core.sync" | "core.streaming"
                        ) =>
                    {
                        CompanionEvent::State(self.snapshot_state().await)
                    }
                    Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                },
            };
            if writer.write(&event).await.is_err() {
                break;
            }
        }
        session.end().await;
    }
}

fn to_wire_capabilities(caps: PowerCapabilities) -> WirePowerCapabilities {
    WirePowerCapabilities {
        sleep: caps.sleep,
        reboot: caps.reboot,
        shutdown: caps.shutdown,
    }
}

fn from_wire_action(action: WirePowerAction) -> PowerAction {
    match action {
        WirePowerAction::Sleep => PowerAction::Sleep,
        WirePowerAction::Reboot => PowerAction::Reboot,
        WirePowerAction::Shutdown => PowerAction::Shutdown,
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

struct Serve(Weak<Inner>);

#[async_trait]
impl Sessions for Serve {
    async fn opened(&self, session: Session) {
        let Some(inner) = self.0.upgrade() else {
            return session.end().await;
        };
        CompanionControl { inner }.serve(session).await;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use caskade_sync::control::{CompanionCommand, CompanionEvent, MAX_EVENT_BYTES};
    use caskade_sync::{MemoryKeyStore, Purpose, Reach};

    use super::*;
    use crate::model::{Game, GameEntry, InstallState, SourceId};

    struct Node {
        store: LibraryStore,
        devices: Devices,
        accounts: AccountService,
        control: CompanionControl,
        remote_play: RemotePlay,
        bus: Bus,
        _task: tokio::task::JoinHandle<()>,
    }

    async fn start_node(name: &str) -> Node {
        let store = LibraryStore::in_memory().await.unwrap();
        let bus = Bus::default();
        let accounts = AccountService::open(store.clone(), bus.clone())
            .await
            .unwrap();
        let launch = LaunchService::new(store.clone()).with_bus(bus.clone());
        let devices = Devices::with_reach(
            store.clone(),
            accounts.clone(),
            Arc::new(MemoryKeyStore::default()),
            Reach::loopback(),
        );
        let remote_play = RemotePlay::new(store.clone(), devices.clone());
        let control = CompanionControl::new(
            store.clone(),
            devices.clone(),
            accounts.clone(),
            launch,
            remote_play.clone(),
            bus.clone(),
        );
        let task = devices.start();
        // Wait for the loopback endpoint to bind.
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while !devices.status().await.this_device.listening {
            assert!(tokio::time::Instant::now() < deadline, "endpoint bound");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        devices.rename(name).await.unwrap();
        Node {
            store,
            devices,
            accounts,
            control,
            remote_play,
            bus,
            _task: task,
        }
    }

    async fn pair(host: &Node, phone: &Node) -> String {
        let link = host.devices.pairing_link().await.unwrap();
        let paired = phone.devices.accept_pairing_link(&link.url).await.unwrap();
        paired.id
    }

    #[tokio::test]
    async fn paired_companion_controls_host_over_loopback() {
        let host = start_node("Living room TV").await;
        let phone = start_node("Phone").await;

        let mut game = Game::new("Hades II");
        game.platforms = vec!["PC".into()];
        let mut entry = GameEntry::new(&game.id, SourceId::new("steam"), "1145350");
        entry.state = InstallState::Installed;
        host.store.upsert_game(&game).await.unwrap();
        host.store.upsert_entry(&entry).await.unwrap();

        let actions = Arc::new(Mutex::new(Vec::<ControlAction>::new()));
        let recorded = actions.clone();
        host.control.on_action(move |action| {
            recorded.lock().unwrap().push(action);
        });
        let play_reply = host.remote_play.clone();
        let launched_games = Arc::new(Mutex::new(Vec::<String>::new()));
        let launched_ref = launched_games.clone();
        host.remote_play.on_request(move |req| {
            launched_ref.lock().unwrap().push(req.game_id.clone());
            play_reply.finished(&req.id, PlayOutcome::Started);
        });

        let host_id = pair(&host, &phone).await;
        let mut session = phone
            .devices
            .connect(&host_id, Purpose::Control)
            .await
            .unwrap();

        // Initial state pushed on connect.
        let initial: CompanionEvent = session.reader().read(MAX_EVENT_BYTES).await.unwrap();
        match initial {
            CompanionEvent::State(state) => {
                assert_eq!(state.device_name, "Living room TV");
                assert!(state.running_game_id.is_none());
            }
            other => panic!("expected initial State, got {other:?}"),
        }

        // List games returns Hades II.
        session
            .writer()
            .write(&CompanionCommand::ListGames {
                offset: 0,
                limit: 20,
            })
            .await
            .unwrap();
        let listed: CompanionEvent = session.reader().read(MAX_EVENT_BYTES).await.unwrap();
        match listed {
            CompanionEvent::Games { games, total } => {
                assert_eq!(total, 1);
                assert_eq!(games.len(), 1);
                assert_eq!(games[0].title, "Hades II");
                assert!(!games[0].favorite);
            }
            other => panic!("expected Games, got {other:?}"),
        }

        // Toggle favourite updates the store.
        session
            .writer()
            .write(&CompanionCommand::ToggleFavourite {
                game_id: game.id.clone(),
            })
            .await
            .unwrap();
        let toggled: CompanionEvent = session.reader().read(MAX_EVENT_BYTES).await.unwrap();
        assert_eq!(toggled, CompanionEvent::done());
        assert!(
            host.store
                .get_game(&game.id)
                .await
                .unwrap()
                .unwrap()
                .game
                .favorite
        );

        // Launch routes through RemotePlay.
        session
            .writer()
            .write(&CompanionCommand::LaunchGame {
                game_id: game.id.clone(),
            })
            .await
            .unwrap();
        let launch_res: CompanionEvent = session.reader().read(MAX_EVENT_BYTES).await.unwrap();
        assert_eq!(launch_res, CompanionEvent::done());
        assert_eq!(*launched_games.lock().unwrap(), vec![game.id.clone()]);

        // Valid pad action & view navigation reach the shell handler.
        session
            .writer()
            .write(&CompanionCommand::PadAction {
                action: "guide".into(),
            })
            .await
            .unwrap();
        let pad_res: CompanionEvent = session.reader().read(MAX_EVENT_BYTES).await.unwrap();
        assert_eq!(pad_res, CompanionEvent::done());

        session
            .writer()
            .write(&CompanionCommand::OpenView {
                route: "/home".into(),
            })
            .await
            .unwrap();
        let view_res: CompanionEvent = session.reader().read(MAX_EVENT_BYTES).await.unwrap();
        assert_eq!(view_res, CompanionEvent::done());

        // Invalid pad action & non-allowlisted route are rejected cleanly.
        session
            .writer()
            .write(&CompanionCommand::PadAction {
                action: "not.real".into(),
            })
            .await
            .unwrap();
        let bad_pad: CompanionEvent = session.reader().read(MAX_EVENT_BYTES).await.unwrap();
        assert!(matches!(
            bad_pad,
            CompanionEvent::CommandResult { ok: false, .. }
        ));

        session
            .writer()
            .write(&CompanionCommand::OpenView {
                route: "/plugins/arbitrary".into(),
            })
            .await
            .unwrap();
        let bad_view: CompanionEvent = session.reader().read(MAX_EVENT_BYTES).await.unwrap();
        assert!(matches!(
            bad_view,
            CompanionEvent::CommandResult { ok: false, .. }
        ));

        // Bus event triggers a live State push to the companion.
        host.bus.emit(BusEvent::SettingsChanged {
            namespace: "core.console".into(),
            version: 1,
        });
        let pushed: CompanionEvent = session.reader().read(MAX_EVENT_BYTES).await.unwrap();
        assert!(matches!(pushed, CompanionEvent::State(_)));

        let seen = actions.lock().unwrap().clone();
        assert_eq!(
            seen,
            vec![
                ControlAction::PadAction {
                    action: "guide".into()
                },
                ControlAction::OpenView { route: "/".into() },
            ]
        );

        session.end().await;
        host.devices.shutdown().await;
        phone.devices.shutdown().await;
    }

    #[tokio::test]
    async fn unpaired_peer_is_refused_control_session() {
        let host = start_node("Living room TV").await;
        let stranger = start_node("Stranger").await;

        let link = host.devices.pairing_link().await.unwrap();
        let parsed = caskade_sync::PairingLink::parse(&link.url).unwrap();
        let refused = stranger
            .devices
            .connect_to(parsed.addr().clone(), Purpose::Control, None)
            .await;
        assert!(refused.is_err());

        host.devices.shutdown().await;
        stranger.devices.shutdown().await;
    }

    #[tokio::test]
    async fn remote_power_is_opt_in_and_dispatches_when_enabled() {
        let host = start_node("Living room TV").await;
        let phone = start_node("Phone").await;
        let settings = SettingsService::with_bus(host.store.clone(), host.bus.clone());
        settings
            .register(
                crate::settings::SectionDefinition::typed::<SyncSettings>(
                    SyncSettings::NAMESPACE,
                    1,
                )
                .unwrap(),
            )
            .unwrap();
        let power_backend = crate::power::FakePowerBackend::all();
        host.control.set_settings(settings.clone());
        host.control
            .set_power(PowerControl::with_backend(power_backend.clone()));

        let host_id = pair(&host, &phone).await;
        let mut session = phone
            .devices
            .connect(&host_id, Purpose::Control)
            .await
            .unwrap();

        // Default `remotePower = false`: capabilities are hidden and requests refused.
        let initial: CompanionEvent = session.reader().read(MAX_EVENT_BYTES).await.unwrap();
        match initial {
            CompanionEvent::State(state) => {
                assert!(state.power_capabilities.is_empty());
            }
            other => panic!("expected State, got {other:?}"),
        }

        session
            .writer()
            .write(&CompanionCommand::PowerAction {
                action: WirePowerAction::Sleep,
            })
            .await
            .unwrap();
        let refused: CompanionEvent = session.reader().read(MAX_EVENT_BYTES).await.unwrap();
        assert!(matches!(
            refused,
            CompanionEvent::CommandResult {
                ok: false,
                message: Some(ref msg),
                ..
            } if msg.contains("turned off")
        ));
        assert!(power_backend.actions().is_empty());

        // Enabling `core.sync.remotePower` pushes a fresh State with capabilities.
        let sync_settings = SyncSettings {
            remote_power: true,
            ..Default::default()
        };
        settings
            .set(
                SyncSettings::NAMESPACE,
                serde_json::to_value(&sync_settings).unwrap(),
                None,
            )
            .await
            .unwrap();
        let pushed: CompanionEvent = session.reader().read(MAX_EVENT_BYTES).await.unwrap();
        match pushed {
            CompanionEvent::State(state) => {
                assert!(state.power_capabilities.sleep);
                assert!(state.power_capabilities.reboot);
                assert!(state.power_capabilities.shutdown);
            }
            other => panic!("expected updated State after remotePower toggle, got {other:?}"),
        }

        // Now Sleep and Reboot dispatch to the host's PowerControl backend.
        for wire in [WirePowerAction::Sleep, WirePowerAction::Reboot] {
            session
                .writer()
                .write(&CompanionCommand::PowerAction { action: wire })
                .await
                .unwrap();
            let reply: CompanionEvent = session.reader().read(MAX_EVENT_BYTES).await.unwrap();
            assert_eq!(reply, CompanionEvent::done());
        }
        assert_eq!(
            power_backend.actions(),
            vec![PowerAction::Sleep, PowerAction::Reboot]
        );

        session.end().await;
        host.devices.shutdown().await;
        phone.devices.shutdown().await;
    }

    /// Sends `command` and reads its result, skipping pushed state.
    async fn result_of(session: &mut Session, command: CompanionCommand) -> CompanionEvent {
        session.writer().write(&command).await.unwrap();
        loop {
            let event: CompanionEvent = session.reader().read(MAX_EVENT_BYTES).await.unwrap();
            if !matches!(event, CompanionEvent::State(_)) {
                return event;
            }
        }
    }

    fn assert_refused(event: CompanionEvent, expected: &str) {
        match event {
            CompanionEvent::CommandResult {
                ok: false,
                message: Some(_),
                code: Some(code),
                request_id: None,
            } => assert_eq!(code, expected),
            other => panic!("expected a {expected} refusal, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn remote_install_requests_are_gated_and_queue_through_the_hook() {
        use crate::accounts::{
            AccountAccess, AccountRole, DEFAULT_AVATAR, NewAccount, Permissions,
        };

        let host = start_node("Living room TV").await;
        let phone = start_node("Phone").await;
        let settings = SettingsService::with_bus(host.store.clone(), host.bus.clone());
        settings
            .register(
                crate::settings::SectionDefinition::typed::<SyncSettings>(
                    SyncSettings::NAMESPACE,
                    1,
                )
                .unwrap(),
            )
            .unwrap();
        host.control.set_settings(settings.clone());

        let host_id = pair(&host, &phone).await;
        let mut session = phone
            .devices
            .connect(&host_id, Purpose::Control)
            .await
            .unwrap();
        match session.reader().read(MAX_EVENT_BYTES).await.unwrap() {
            CompanionEvent::State(state) => assert!(!state.can_request_install),
            other => panic!("expected State, got {other:?}"),
        }
        let install = |url: &str| CompanionCommand::RequestInstall { url: url.into() };
        let https = "https://example.invalid/game.zip?token=secret";

        // Without the application layer's queue, nothing is taken.
        assert_refused(result_of(&mut session, install(https)).await, "disabled");

        let asked = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = asked.clone();
        host.control.on_install_request(move |url| {
            seen.lock().unwrap().push(url.clone());
            Box::pin(async move {
                if url.starts_with("https://") {
                    Ok("req-1".to_owned())
                } else {
                    Err(InstallRefusal::InvalidUrl("not that".into()))
                }
            })
        });
        assert!(host.control.snapshot_state().await.can_request_install);
        assert_eq!(
            result_of(&mut session, install(https)).await,
            CompanionEvent::CommandResult {
                ok: true,
                message: None,
                code: None,
                request_id: Some("req-1".into()),
            }
        );
        assert_refused(
            result_of(&mut session, install("file:///etc/passwd")).await,
            "invalidUrl",
        );

        // Remote control off: refused before the queue is asked.
        let set_remote_play = |remote_play| {
            let settings = settings.clone();
            async move {
                let value = SyncSettings {
                    remote_play,
                    ..Default::default()
                };
                settings
                    .set(
                        SyncSettings::NAMESPACE,
                        serde_json::to_value(&value).unwrap(),
                        None,
                    )
                    .await
                    .unwrap();
            }
        };
        set_remote_play(false).await;
        assert!(!host.control.snapshot_state().await.can_request_install);
        assert_refused(result_of(&mut session, install(https)).await, "disabled");
        set_remote_play(true).await;

        // A standard account that may not install, then nobody signed in.
        let admin = host.accounts.signed_in().unwrap();
        host.accounts
            .set_pin(&admin.id, Some("2468".into()))
            .await
            .unwrap();
        let kid = host
            .accounts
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
        host.accounts.sign_in(&kid.id, None).await.unwrap();
        assert!(!host.control.snapshot_state().await.can_request_install);
        assert_refused(result_of(&mut session, install(https)).await, "forbidden");
        host.accounts.sign_out();
        assert_refused(result_of(&mut session, install(https)).await, "forbidden");

        assert_eq!(
            *asked.lock().unwrap(),
            vec![https.to_owned(), "file:///etc/passwd".to_owned()],
            "only permitted requests reach the queue"
        );

        session.end().await;
        host.devices.shutdown().await;
        phone.devices.shutdown().await;
    }

    /// A streaming host that answers with `id` and takes the code `1234`.
    struct FakeStreaming {
        id: Mutex<Option<String>>,
        codes: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl CompanionStreaming for FakeStreaming {
        async fn host_id(&self) -> Option<String> {
            self.id.lock().unwrap().clone()
        }

        async fn pair(&self, code: &str) -> Result<(), StreamPairRefusal> {
            self.codes.lock().unwrap().push(code.to_owned());
            match code {
                "1234" => Ok(()),
                "0000" => Err(StreamPairRefusal::NoRequest("nobody waits".into())),
                _ => Err(StreamPairRefusal::InvalidCode("four digits".into())),
            }
        }
    }

    /// Games read `ListGames` returns, by title.
    async fn listed(session: &mut Session) -> Vec<CompanionGame> {
        match result_of(
            session,
            CompanionCommand::ListGames {
                offset: 0,
                limit: 20,
            },
        )
        .await
        {
            CompanionEvent::Games { mut games, .. } => {
                games.sort_by(|a, b| a.title.cmp(&b.title));
                games
            }
            other => panic!("expected Games, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn streaming_hosts_name_their_apps_and_take_pairing_codes_from_admins() {
        use crate::accounts::{
            AccountAccess, AccountRole, DEFAULT_AVATAR, NewAccount, Permissions,
        };
        use crate::model::LaunchSpec;

        let host = start_node("Living room TV").await;
        let phone = start_node("Phone").await;
        // Installed and playable, installed without a launch, and not installed.
        for (title, installed, launch) in [
            ("Hades II", true, true),
            ("Loose Files", true, false),
            ("Wishlist", false, true),
        ] {
            let game = Game::new(title);
            let mut entry = GameEntry::new(&game.id, SourceId::new("steam"), title);
            if installed {
                entry.state = InstallState::Installed;
            }
            if launch {
                entry.launch = Some(LaunchSpec::Uri {
                    uri: "steam://rungameid/1".into(),
                });
            }
            host.store.upsert_game(&game).await.unwrap();
            host.store.upsert_entry(&entry).await.unwrap();
        }

        let host_id = pair(&host, &phone).await;
        let mut session = phone
            .devices
            .connect(&host_id, Purpose::Control)
            .await
            .unwrap();
        match session.reader().read(MAX_EVENT_BYTES).await.unwrap() {
            CompanionEvent::State(state) => {
                assert!(state.stream_host_id.is_none());
                assert!(!state.can_pair_stream);
            }
            other => panic!("expected State, got {other:?}"),
        }
        // Without a streaming host nothing is offered or paired.
        assert!(
            listed(&mut session)
                .await
                .iter()
                .all(|g| g.stream_app.is_none())
        );
        let pair_stream = |code: &str| CompanionCommand::PairStream { code: code.into() };
        assert_refused(
            result_of(&mut session, pair_stream("1234")).await,
            "notHosting",
        );

        // A host that isn't answering offers nothing either.
        let streaming = Arc::new(FakeStreaming {
            id: Mutex::new(None),
            codes: Mutex::default(),
        });
        host.control.set_streaming(streaming.clone());
        let state = host.control.snapshot_state().await;
        assert!(state.stream_host_id.is_none());
        assert!(!state.can_pair_stream);
        assert!(
            listed(&mut session)
                .await
                .iter()
                .all(|g| g.stream_app.is_none())
        );
        *streaming.id.lock().unwrap() = Some("HOST-UNIQUE-ID".into());

        let state = host.control.snapshot_state().await;
        assert_eq!(state.stream_host_id.as_deref(), Some("HOST-UNIQUE-ID"));
        assert!(state.can_pair_stream, "the lone admin may pair");
        let games = listed(&mut session).await;
        let apps: Vec<_> = games
            .iter()
            .map(|g| (g.title.as_str(), g.stream_app.as_deref()))
            .collect();
        assert_eq!(
            apps,
            vec![
                ("Hades II", Some("Hades II")),
                ("Loose Files", None),
                ("Wishlist", None),
            ],
            "only installed, playable games are on the host"
        );

        assert_eq!(
            result_of(&mut session, pair_stream("1234")).await,
            CompanionEvent::done()
        );
        assert_refused(
            result_of(&mut session, pair_stream("0000")).await,
            "noPairRequest",
        );
        assert_refused(
            result_of(&mut session, pair_stream("12a4")).await,
            "invalidCode",
        );

        // Only an admin pairs: a standard account, then nobody signed in.
        let admin = host.accounts.signed_in().unwrap();
        host.accounts
            .set_pin(&admin.id, Some("2468".into()))
            .await
            .unwrap();
        let kid = host
            .accounts
            .create(NewAccount {
                name: "Kid".into(),
                avatar: DEFAULT_AVATAR.into(),
                access: AccountAccess {
                    role: AccountRole::Standard,
                    permissions: Permissions {
                        settings: Vec::new(),
                        install: true,
                    },
                    max_age: None,
                    unrated_needs_pin: false,
                },
                pin: None,
            })
            .await
            .unwrap();
        host.accounts.sign_in(&kid.id, None).await.unwrap();
        let state = host.control.snapshot_state().await;
        assert!(state.stream_host_id.is_some(), "anyone may stream");
        assert!(!state.can_pair_stream);
        assert_refused(
            result_of(&mut session, pair_stream("1234")).await,
            "forbidden",
        );
        host.accounts.sign_out();
        assert_refused(
            result_of(&mut session, pair_stream("1234")).await,
            "forbidden",
        );

        assert_eq!(
            *streaming.codes.lock().unwrap(),
            vec!["1234".to_owned(), "0000".to_owned(), "12a4".to_owned()],
            "refused requests never reach the host"
        );

        session.end().await;
        host.devices.shutdown().await;
        phone.devices.shutdown().await;
    }

    #[tokio::test]
    async fn update_game_notes_persists_per_account_and_honours_gating() {
        let host = start_node("Host").await;
        let phone = start_node("Phone").await;
        let host_id = pair(&host, &phone).await;

        let mut game = Game::new("Chrono Trigger");
        game.id = "g-notes".into();
        host.store.upsert_game(&game).await.unwrap();

        let mut session = phone
            .devices
            .connect(&host_id, Purpose::Control)
            .await
            .unwrap();
        // Consume initial state snapshot.
        let _: CompanionEvent = session.reader().read(MAX_EVENT_BYTES).await.unwrap();

        // Update notes succeeds for active account.
        session
            .writer()
            .write(&CompanionCommand::UpdateGameNotes {
                game_id: "g-notes".into(),
                notes: "Password: LARA".into(),
            })
            .await
            .unwrap();
        let reply: CompanionEvent = session.reader().read(MAX_EVENT_BYTES).await.unwrap();
        assert_eq!(reply, CompanionEvent::done());

        let admin = host.accounts.active_id().unwrap();
        let saved = host
            .store
            .get_game_note(&admin, "g-notes")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(saved.body, "Password: LARA");

        // Unknown game returns invalidNotes refusal.
        session
            .writer()
            .write(&CompanionCommand::UpdateGameNotes {
                game_id: "does-not-exist".into(),
                notes: "hello".into(),
            })
            .await
            .unwrap();
        let reply: CompanionEvent = session.reader().read(MAX_EVENT_BYTES).await.unwrap();
        match reply {
            CompanionEvent::CommandResult {
                ok: false,
                code: Some(code),
                ..
            } => assert_eq!(code, result_code::INVALID_NOTES),
            other => panic!("expected invalidNotes refusal, got {other:?}"),
        }

        // Signed-out host refuses with forbidden.
        host.accounts.sign_out();
        let reply = result_of(
            &mut session,
            CompanionCommand::UpdateGameNotes {
                game_id: "g-notes".into(),
                notes: "blocked".into(),
            },
        )
        .await;
        match reply {
            CompanionEvent::CommandResult {
                ok: false,
                code: Some(code),
                ..
            } => assert_eq!(code, result_code::FORBIDDEN),
            other => panic!("expected forbidden refusal, got {other:?}"),
        }

        session.end().await;
        host.devices.shutdown().await;
        phone.devices.shutdown().await;
    }
}
