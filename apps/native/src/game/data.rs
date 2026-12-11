//! What a game's page reads and changes through the app's services, which
//! fixtures mode doesn't have: its installs' updates, its releases' launch
//! actions, separating a release. [`PageData`] is the running app's by
//! default; a test provides one of its own (`use_context_provider`).

use super::launch::Answer;
use crate::data::{change, require_services, unavailable};
use caskade_core::db::PlaytimeBreakdown;
use caskade_core::emulation::{ArgsOverride, EmulatorTarget, GameEmulation};
use caskade_core::launch::ReleaseActions;
use caskade_core::model::EntryActionSettings;
use caskade_core::store_accounts::OwnedRelease;
use caskade_core::sync::copies::PeerCopy;
use caskade_core::updates::GameUpdate;
use dioxus_native::prelude::*;
use std::rc::Rc;

/// A local account: its id and name.
pub type Account = (String, String);

/// A change to a game's IGDB match.
#[derive(Debug, Clone, PartialEq)]
pub enum IgdbChange {
    /// This IGDB game, or none ("Not on IGDB").
    Set(Option<String>),
    /// Match it again automatically.
    Rematch,
    /// Fetch the IGDB game's details again.
    Refresh,
}

/// A change to an install's updates.
#[derive(Debug, Clone, PartialEq)]
pub enum UpdateChange {
    /// Stop offering this release; `None` offers every release again.
    Skip(Option<String>),
    /// Ask the provider for its newest release now.
    Check,
    /// Offer prereleases too, or stop.
    Prereleases(bool),
}

/// One achievement's picture, as its service has it: locked or not.
#[derive(Debug, Clone, PartialEq)]
pub struct AchievementIcon {
    pub game_id: String,
    pub store_account_id: String,
    pub product_id: String,
    pub achievement_id: String,
    pub locked: bool,
}

#[derive(Clone)]
pub struct PageData {
    /// The updates of game `0`'s followed installs.
    pub updates: Rc<dyn Fn(String) -> Answer<Vec<GameUpdate>>>,
    /// Changes entry `0`'s updates.
    pub change_update: Rc<dyn Fn(String, UpdateChange) -> Answer<GameUpdate>>,
    /// Installs entry `0`'s newest release: the job's id.
    pub install_update: Rc<dyn Fn(String) -> Answer<String>>,
    /// Game `0`'s releases with their launch actions.
    pub actions: Rc<dyn Fn(String) -> Answer<Vec<ReleaseActions>>>,
    /// Saves release `1`'s (of game `0`) action settings.
    pub save_action_settings:
        Rc<dyn Fn(String, String, EntryActionSettings) -> Answer<EntryActionSettings>>,
    /// Moves entry `0` out into a game of its own: that game's id.
    pub separate: Rc<dyn Fn(String) -> Answer<String>>,
    /// Emulated entry `0`'s emulator, discs, BIOS and readiness.
    pub emulation: Rc<dyn Fn(String) -> Answer<GameEmulation>>,
    /// Sets entry `0`'s emulator and arguments.
    pub set_emulation: Rc<dyn Fn(String, EmulatorTarget, ArgsOverride) -> Answer<GameEmulation>>,
    /// Splits a command line into arguments, as a shell would.
    pub split_args: Rc<dyn Fn(String) -> Answer<Vec<String>>>,
    /// Game `0`'s releases its store accounts own.
    pub owned: Rc<dyn Fn(String) -> Answer<Vec<OwnedRelease>>>,
    /// Installs owned entry `0` through its store's launcher.
    pub owned_install: Rc<dyn Fn(String) -> Answer<()>>,
    /// Stops waiting for owned entry `0`'s install.
    pub owned_cancel: Rc<dyn Fn(String) -> Answer<()>>,
    /// Where game `0`'s play time comes from.
    pub playtime: Rc<dyn Fn(String) -> Answer<PlaytimeBreakdown>>,
    /// Game `0`'s copies on paired devices.
    pub copies: Rc<dyn Fn(String) -> Answer<Vec<PeerCopy>>>,
    /// Copies game `0` here from device `1`: an install job.
    pub copy_here: Rc<dyn Fn(String, String) -> Answer<()>>,
    /// Starts game `0` on device `1`, waking it first when it can.
    pub play_on: Rc<dyn Fn(String, String) -> Answer<()>>,
    /// Game `0`'s IGDB match; `None` before one was tried.
    pub igdb: Rc<dyn Fn(String) -> Answer<Option<caskade_core::metadata::GameIgdb>>>,
    /// Changes game `0`'s match: the match after (another game's id when
    /// the game merged into it).
    pub igdb_change:
        Rc<dyn Fn(String, IgdbChange) -> Answer<Option<caskade_core::metadata::GameIgdb>>>,
    /// IGDB games for a title.
    pub igdb_search: Rc<dyn Fn(String) -> Answer<Vec<caskade_core::igdb::IgdbGame>>>,
    /// Game `0`'s age ratings.
    pub age_ratings: Rc<dyn Fn(String) -> Answer<Vec<caskade_core::igdb::IgdbAgeRating>>>,
    /// Plays YouTube video `0` in the video window, titled `1`.
    pub play_video: Rc<dyn Fn(String, String) -> Result<(), String>>,
    /// Game `0`'s save versions; `None` where saves aren't kept.
    pub save_history:
        Rc<dyn Fn(String) -> Answer<Option<caskade_core::saves::versions::SaveHistory>>>,
    /// Where entry `0`'s saves are on this device.
    pub save_locations: Rc<dyn Fn(String) -> Answer<Vec<String>>>,
    /// Puts version `1` of entry `0`'s saves in place.
    pub save_restore: Rc<dyn Fn(String, String) -> Answer<()>>,
    /// Settles a conflict: version `1` for entry `0`.
    pub save_choose: Rc<dyn Fn(String, String) -> Answer<()>>,
    /// Shows entry `0`'s save location `1` in the file manager.
    pub save_reveal: Rc<dyn Fn(String, u32) -> Answer<()>>,
    /// The local accounts, by id, with their names.
    pub accounts: Rc<dyn Fn() -> Answer<Vec<Account>>>,
    /// Game `0`'s achievement sets, one per store account that has it.
    pub achievements:
        Rc<dyn Fn(String) -> Answer<Vec<caskade_achievements::achievements::AchievementSet>>>,
    /// Fetches game `0`'s sets now.
    pub achievements_refresh:
        Rc<dyn Fn(String) -> Answer<Vec<caskade_achievements::achievements::AchievementSet>>>,
    /// Stops a refresh of game `0`'s sets.
    pub achievements_cancel: Rc<dyn Fn(String) -> Answer<()>>,
    /// An achievement's picture from its service, cached: its URL; `None`
    /// without one, or when it can't load.
    pub achievement_icon: Rc<dyn Fn(AchievementIcon) -> Answer<Option<String>>>,
    /// Game `0`'s fan ports; `None` where the catalogue isn't there.
    pub ports: Rc<dyn Fn(String) -> Answer<Option<caskade_core::ports::GamePorts>>>,
    /// Installs project `1` as a port of game `0`: the job's id.
    pub install_port: Rc<dyn Fn(String, String) -> Answer<String>>,
    /// The active account's personal notes for game `0` (#225).
    pub notes: Rc<dyn Fn(String) -> Answer<Option<caskade_core::db::GameNote>>>,
    /// Saves or clears personal notes for game `0` (#225).
    pub set_notes: Rc<dyn Fn(String, String) -> Answer<Option<caskade_core::db::GameNote>>>,
    /// Per-game Controls at a glance (#215).
    pub controls: Rc<dyn Fn(String) -> Answer<Option<caskade_core::emulation::GameControls>>>,
    /// Saves or clears per-game Controls at a glance (#215).
    pub set_controls: Rc<
        dyn Fn(
            String,
            caskade_core::emulation::GameControls,
        ) -> Answer<Option<caskade_core::emulation::GameControls>>,
    >,
    /// Per-game Libretro cheats (#216).
    pub cheats: Rc<dyn Fn(String) -> Answer<Option<caskade_core::emulation::GameCheats>>>,
    /// Imports a `.cht` file for game `0` (#216).
    pub import_cheats:
        Rc<dyn Fn(String, std::path::PathBuf) -> Answer<caskade_core::emulation::GameCheats>>,
    /// Saves toggled cheats or clears them (#216).
    pub set_cheats: Rc<
        dyn Fn(
            String,
            caskade_core::emulation::GameCheats,
        ) -> Answer<Option<caskade_core::emulation::GameCheats>>,
    >,
    /// Reads a per-system or per-game controller remap (#214).
    pub remap: Rc<dyn Fn(String) -> Answer<Option<caskade_core::emulation::ControllerRemap>>>,
    /// Saves a controller remap (#214).
    pub set_remap: Rc<
        dyn Fn(
            caskade_core::emulation::ControllerRemap,
        ) -> Answer<Option<caskade_core::emulation::ControllerRemap>>,
    >,
    /// Resets a controller remap (#214).
    pub reset_remap: Rc<dyn Fn(String) -> Answer<()>>,
}

impl PartialEq for PageData {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.updates, &other.updates)
    }
}

impl PageData {
    /// The running app's; without its services, nothing is followed, no
    /// release has actions, and changes say they aren't available.
    pub fn of_app() -> Self {
        Self {
            updates: Rc::new(|game_id| {
                Box::pin(async move {
                    let Some(updates) =
                        crate::shell::services().and_then(|services| services.updates.as_ref())
                    else {
                        return Ok(Vec::new());
                    };
                    change(async move {
                        caskade_app::commands::updates::game_updates(updates, &game_id).await
                    })
                    .await
                })
            }),
            change_update: Rc::new(|entry_id, update| {
                Box::pin(async move {
                    let updates = require_services()?
                        .updates
                        .as_ref()
                        .ok_or_else(unavailable)?;
                    change(async move {
                        use caskade_app::commands::updates as commands;
                        match update {
                            UpdateChange::Skip(version) => {
                                commands::game_update_skip(updates, &entry_id, version).await
                            }
                            UpdateChange::Check => {
                                commands::game_update_check(updates, &entry_id).await
                            }
                            UpdateChange::Prereleases(on) => {
                                commands::game_update_prereleases(updates, &entry_id, on).await
                            }
                        }
                    })
                    .await
                })
            }),
            install_update: Rc::new(|entry_id| {
                Box::pin(async move {
                    let services = require_services()?;
                    let updates = services.updates.as_ref().ok_or_else(unavailable)?;
                    change(async move {
                        caskade_app::commands::updates::game_update_install(
                            updates,
                            &services.launch,
                            &entry_id,
                        )
                        .await
                        .map(|job| job.id)
                    })
                    .await
                })
            }),
            actions: Rc::new(|game_id| {
                Box::pin(async move {
                    let Some(services) = crate::shell::services() else {
                        return Ok(Vec::new());
                    };
                    change(async move {
                        caskade_app::commands::actions::game_actions(&services.store, &game_id)
                            .await
                    })
                    .await
                })
            }),
            save_action_settings: Rc::new(|game_id, entry_id, settings| {
                Box::pin(async move {
                    let services = require_services()?;
                    change(async move {
                        caskade_app::commands::actions::game_action_settings_save(
                            &services.store,
                            &services.bus,
                            &game_id,
                            &entry_id,
                            settings,
                        )
                        .await
                    })
                    .await
                })
            }),
            separate: Rc::new(|entry_id| {
                Box::pin(async move {
                    let services = require_services()?;
                    change(async move {
                        caskade_app::commands::igdb::game_separate_entry(
                            &services.metadata,
                            &entry_id,
                        )
                        .await
                    })
                    .await
                })
            }),
            emulation: Rc::new(|entry_id| {
                Box::pin(async move {
                    let services = require_services()?;
                    change(async move {
                        caskade_app::commands::emulation::emulation_game(
                            &services.emulation,
                            &entry_id,
                        )
                        .await
                    })
                    .await
                })
            }),
            set_emulation: Rc::new(|entry_id, target, args| {
                Box::pin(async move {
                    let services = require_services()?;
                    change(async move {
                        caskade_app::commands::emulation::emulation_game_set(
                            &services.emulation,
                            &entry_id,
                            target,
                            args,
                        )
                        .await
                    })
                    .await
                })
            }),
            split_args: Rc::new(|text| {
                Box::pin(async move { caskade_app::commands::emulation::args_split(&text) })
            }),
            owned: Rc::new(|game_id| {
                Box::pin(async move {
                    let Some(services) = crate::shell::services() else {
                        return Ok(Vec::new());
                    };
                    change(async move {
                        caskade_app::commands::store_accounts::game_owned_releases(
                            &services.store_accounts,
                            Some(&services.discovery_controller),
                            &game_id,
                        )
                        .await
                    })
                    .await
                })
            }),
            owned_install: Rc::new(|entry_id| {
                Box::pin(async move {
                    let services = require_services()?;
                    change(async move {
                        caskade_app::commands::store_accounts::owned_install(
                            &services.store_accounts,
                            Some(&services.discovery_controller),
                            &entry_id,
                        )
                        .await
                        .map(drop)
                    })
                    .await
                })
            }),
            owned_cancel: Rc::new(|entry_id| {
                Box::pin(async move {
                    let services = require_services()?;
                    caskade_app::commands::store_accounts::owned_install_cancel(
                        &services.store_accounts,
                        &entry_id,
                    );
                    Ok(())
                })
            }),
            playtime: Rc::new(|game_id| {
                Box::pin(async move {
                    let services = require_services()?;
                    change(async move {
                        caskade_app::commands::store_accounts::game_playtime(
                            &services.store,
                            &game_id,
                        )
                        .await
                    })
                    .await
                })
            }),
            copies: Rc::new(|game_id| {
                Box::pin(async move {
                    let Some(devices) = crate::shell::services()
                        .and_then(caskade_ui_data::devices::OtherDevices::of)
                    else {
                        return Ok(Vec::new());
                    };
                    change(async move { devices.copies(&game_id).await }).await
                })
            }),
            copy_here: Rc::new(|game_id, device_id| {
                Box::pin(async move {
                    let services = require_services()?;
                    let install = services.install.as_ref().ok_or_else(unavailable)?;
                    change(async move {
                        caskade_app::commands::copies::game_copy_here(
                            install,
                            &services.store,
                            &services.devices,
                            game_id,
                            device_id,
                            None,
                        )
                        .await
                        .map(drop)
                    })
                    .await
                })
            }),
            play_on: Rc::new(|game_id, device_id| {
                Box::pin(async move {
                    let devices = crate::shell::services()
                        .and_then(caskade_ui_data::devices::OtherDevices::of)
                        .ok_or_else(unavailable)?;
                    change(async move { devices.play_on(&game_id, &device_id).await }).await
                })
            }),
            igdb: Rc::new(|game_id| {
                Box::pin(async move {
                    let services = require_services()?;
                    change(async move {
                        caskade_app::commands::igdb::game_igdb(&services.metadata, &game_id).await
                    })
                    .await
                })
            }),
            igdb_change: Rc::new(|game_id, what| {
                Box::pin(async move {
                    let services = require_services()?;
                    change(async move {
                        use caskade_app::commands::igdb as commands;
                        let metadata = &services.metadata;
                        match what {
                            IgdbChange::Set(id) => commands::game_igdb_set(metadata, &game_id, id)
                                .await
                                .map(Some),
                            IgdbChange::Rematch => {
                                commands::game_igdb_rematch(metadata, &game_id).await
                            }
                            IgdbChange::Refresh => {
                                commands::game_igdb_refresh(metadata, &game_id).await
                            }
                        }
                    })
                    .await
                })
            }),
            igdb_search: Rc::new(|query| {
                Box::pin(async move {
                    let services = require_services()?;
                    change(async move {
                        caskade_app::commands::igdb::igdb_search(&services.igdb, &query, 12).await
                    })
                    .await
                })
            }),
            age_ratings: Rc::new(|game_id| {
                Box::pin(async move {
                    let Some(services) = crate::shell::services() else {
                        return Ok(Vec::new());
                    };
                    change(async move {
                        caskade_app::commands::igdb::game_age_ratings(&services.store, &game_id)
                            .await
                            .map(|ratings| {
                                ratings.map(|ratings| ratings.ratings).unwrap_or_default()
                            })
                    })
                    .await
                })
            }),
            play_video: Rc::new(|video_id, title| {
                caskade_app::commands::video::video_play(
                    crate::shell::video_window(),
                    &video_id,
                    &title,
                    caskade_app::commands::video::VideoPlacement::Anywhere,
                )
            }),
            save_history: Rc::new(|game_id| {
                Box::pin(async move {
                    let Some(services) = crate::shell::services() else {
                        return Ok(None);
                    };
                    change(async move {
                        caskade_app::commands::saves::game_save_history(
                            &services.save_versions,
                            game_id,
                        )
                        .await
                        .map(Some)
                    })
                    .await
                })
            }),
            save_locations: Rc::new(|entry_id| {
                Box::pin(async move {
                    let Some(services) = crate::shell::services() else {
                        return Ok(Vec::new());
                    };
                    change(async move {
                        caskade_app::commands::saves::game_saves_state(
                            &services.store,
                            &services.ludusavi,
                            &services.emulation,
                            entry_id,
                        )
                        .await
                        .map(|state| {
                            state
                                .locations
                                .into_iter()
                                .map(|location| location.spec.path)
                                .collect()
                        })
                    })
                    .await
                })
            }),
            save_restore: Rc::new(|entry_id, version_id| {
                Box::pin(async move {
                    let services = require_services()?;
                    change(async move {
                        caskade_app::commands::saves::game_saves_restore(
                            &services.save_versions,
                            entry_id,
                            version_id,
                        )
                        .await
                        .map(drop)
                    })
                    .await
                })
            }),
            save_choose: Rc::new(|entry_id, version_id| {
                Box::pin(async move {
                    let services = require_services()?;
                    change(async move {
                        caskade_app::commands::saves::game_saves_choose(
                            &services.save_versions,
                            entry_id,
                            version_id,
                        )
                        .await
                        .map(drop)
                    })
                    .await
                })
            }),
            save_reveal: Rc::new(|entry_id, location| {
                Box::pin(async move {
                    let services = require_services()?;
                    change(async move {
                        caskade_app::commands::saves::game_saves_reveal(
                            &services.save_versions,
                            entry_id,
                            location,
                        )
                        .await
                    })
                    .await
                })
            }),
            accounts: Rc::new(|| {
                Box::pin(async move {
                    let Some(services) = crate::shell::services() else {
                        return Ok(Vec::new());
                    };
                    change(async move {
                        caskade_app::commands::accounts::accounts_list(&services.accounts)
                            .await
                            .map(|list| {
                                list.accounts
                                    .into_iter()
                                    .map(|account| (account.id, account.name))
                                    .collect()
                            })
                    })
                    .await
                })
            }),
            achievements: Rc::new(|game_id| {
                Box::pin(async move {
                    let Some(services) = crate::shell::services() else {
                        return Ok(Vec::new());
                    };
                    change(async move {
                        caskade_app::commands::achievements::game_achievements(
                            &services.achievements,
                            &services.accounts,
                            game_id,
                        )
                        .await
                    })
                    .await
                })
            }),
            achievements_refresh: Rc::new(|game_id| {
                Box::pin(async move {
                    let services = require_services()?;
                    change(async move {
                        caskade_app::commands::achievements::game_achievements_refresh(
                            &services.achievements,
                            &services.accounts,
                            game_id,
                        )
                        .await
                    })
                    .await
                })
            }),
            achievements_cancel: Rc::new(|game_id| {
                Box::pin(async move {
                    let services = require_services()?;
                    change(async move {
                        caskade_app::commands::achievements::game_achievements_cancel(
                            &services.achievements,
                            game_id,
                        )
                        .await
                        .map(drop)
                    })
                    .await
                })
            }),
            achievement_icon: Rc::new(|icon| {
                Box::pin(async move {
                    let Some(services) = crate::shell::services() else {
                        return Ok(None);
                    };
                    change(async move {
                        caskade_app::commands::achievement_icons::game_achievement_icon(
                            &services.achievements,
                            &services.accounts,
                            &services.achievement_icons,
                            &icon.game_id,
                            &icon.store_account_id,
                            &icon.product_id,
                            &icon.achievement_id,
                            icon.locked,
                        )
                        .await
                    })
                    .await
                    .map(|cached| {
                        cached.and_then(|cached| crate::library::cached_url(&cached.cached_path))
                    })
                })
            }),
            ports: Rc::new(|game_id| {
                Box::pin(async move {
                    let Some(services) = crate::shell::services() else {
                        return Ok(None);
                    };
                    change(async move {
                        caskade_app::commands::ports::game_ports(
                            &services.ports,
                            &services.store,
                            &services.hasheous,
                            &game_id,
                        )
                        .await
                        .map(Some)
                    })
                    .await
                })
            }),
            install_port: Rc::new(|game_id, project| {
                Box::pin(async move {
                    let services = require_services()?;
                    let install = services.install.as_ref().ok_or_else(unavailable)?;
                    change(async move {
                        caskade_app::commands::ports::game_port_install(
                            &services.ports,
                            &services.store,
                            install,
                            &game_id,
                            &project,
                            None,
                        )
                        .await
                        .map(|job| job.id)
                    })
                    .await
                })
            }),
            notes: Rc::new(|game_id| {
                Box::pin(async move {
                    let Some(services) = crate::shell::services() else {
                        return Ok(None);
                    };
                    change(async move {
                        caskade_app::commands::game_edit::game_notes_get(
                            &services.store,
                            &services.accounts,
                            game_id,
                        )
                        .await
                    })
                    .await
                })
            }),
            set_notes: Rc::new(|game_id, body| {
                Box::pin(async move {
                    let services = require_services()?;
                    change(async move {
                        caskade_app::commands::game_edit::game_notes_set(
                            &services.store,
                            &services.accounts,
                            &services.bus,
                            game_id,
                            body,
                        )
                        .await
                    })
                    .await
                })
            }),
            controls: Rc::new(|game_id| {
                Box::pin(async move {
                    let Some(services) = crate::shell::services() else {
                        return Ok(None);
                    };
                    change(async move {
                        caskade_app::commands::emulation::game_controls_get(
                            &services.store,
                            &game_id,
                        )
                        .await
                    })
                    .await
                })
            }),
            set_controls: Rc::new(|game_id, controls| {
                Box::pin(async move {
                    let services = require_services()?;
                    change(async move {
                        caskade_app::commands::emulation::game_controls_set(
                            &services.store,
                            &services.bus,
                            game_id,
                            controls,
                        )
                        .await
                    })
                    .await
                })
            }),
            cheats: Rc::new(|game_id| {
                Box::pin(async move {
                    let Some(services) = crate::shell::services() else {
                        return Ok(None);
                    };
                    change(async move {
                        caskade_app::commands::emulation::game_cheats_get(&services.store, &game_id)
                            .await
                    })
                    .await
                })
            }),
            import_cheats: Rc::new(|game_id, path| {
                Box::pin(async move {
                    let services = require_services()?;
                    change(async move {
                        caskade_app::commands::emulation::game_cheats_import(
                            &services.store,
                            &services.bus,
                            game_id,
                            path,
                        )
                        .await
                    })
                    .await
                })
            }),
            set_cheats: Rc::new(|game_id, cheats| {
                Box::pin(async move {
                    let services = require_services()?;
                    change(async move {
                        caskade_app::commands::emulation::game_cheats_set(
                            &services.store,
                            &services.bus,
                            game_id,
                            cheats,
                        )
                        .await
                    })
                    .await
                })
            }),
            remap: Rc::new(|scope_key| {
                Box::pin(async move {
                    let Some(services) = crate::shell::services() else {
                        return Ok(None);
                    };
                    change(async move {
                        caskade_app::commands::emulation::controller_remap_get(
                            &services.store,
                            &scope_key,
                        )
                        .await
                    })
                    .await
                })
            }),
            set_remap: Rc::new(|remap| {
                Box::pin(async move {
                    let services = require_services()?;
                    change(async move {
                        caskade_app::commands::emulation::controller_remap_set(
                            &services.store,
                            remap,
                        )
                        .await
                    })
                    .await
                })
            }),
            reset_remap: Rc::new(|scope_key| {
                Box::pin(async move {
                    let services = require_services()?;
                    change(async move {
                        caskade_app::commands::emulation::controller_remap_reset(
                            &services.store,
                            &scope_key,
                        )
                        .await
                    })
                    .await
                })
            }),
        }
    }
}

/// The page's data: a test's, else the app's.
pub fn use_page_data() -> PageData {
    let provided = try_use_context::<PageData>();
    use_hook(move || provided.unwrap_or_else(PageData::of_app))
}

/// Loads `load` (one of [`PageData`]'s answers) and again whenever an app
/// event makes `key` stale, as `crate::data::use_query` does for the
/// library's reads.
pub fn use_answer<T: 'static>(
    key: caskade_ui_data::Key,
    load: impl FnMut() -> Answer<T> + 'static,
) -> crate::data::Query<T> {
    let resource = use_resource(load);
    crate::data::reload_on(&use_context::<crate::data::DataSource>(), key, resource);
    resource
}
