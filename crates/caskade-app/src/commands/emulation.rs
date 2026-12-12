//! Settings → Emulators (#116): emulators, profiles and platform settings
//! over `caskade_core::emulation::EmulationService`.
use caskade_core::bus::{Bus, Event};
use caskade_core::db::LibraryStore;
use caskade_core::emulation::{
    ArgsOverride, ArgvPreview, ControllerRemap, DatVerificationReport, DetectImport, DetectJob,
    EmulationCatalog, EmulationOverview, EmulationService, Emulator, EmulatorTarget, EmulatorView,
    GameCheats, GameControls, GameEmulation, PlatformSettings, PlatformView, ProfileDraft,
    parse_cht, verify_platform_with_dat,
};

use crate::error::{CommandError, conflict, refused, report};

/// Platforms, emulator definitions and the variables reference.
pub fn emulation_catalog(emulation: &EmulationService) -> EmulationCatalog {
    emulation.catalog_view()
}

/// The Settings → Emulators header stats.
pub async fn emulation_overview(
    emulation: &EmulationService,
) -> Result<EmulationOverview, CommandError> {
    emulation.overview().await.map_err(report)
}

/// Every emulator, with its profiles.
pub async fn emulators_list(
    emulation: &EmulationService,
) -> Result<Vec<EmulatorView>, CommandError> {
    emulation.emulators().await.map_err(report)
}

/// Creates (empty id) or updates an emulator and its profiles.
pub async fn emulator_save(
    emulation: &EmulationService,
    emulator: Emulator,
) -> Result<EmulatorView, CommandError> {
    crate::permissions::enforce("emulator_save", serde_json::Value::default)?;
    emulation.save_emulator(emulator).await.map_err(report)
}

/// Deletes an emulator; a conflict when it's already gone.
pub async fn emulator_delete(emulation: &EmulationService, id: &str) -> Result<(), CommandError> {
    crate::permissions::enforce("emulator_delete", serde_json::Value::default)?;
    match emulation.delete_emulator(id).await.map_err(report)? {
        true => Ok(()),
        false => Err(conflict(caskade_core::tr!(
            "This emulator no longer exists."
        ))),
    }
}

/// The command line of a profile being edited, before it is saved.
pub fn profile_preview(emulation: &EmulationService, draft: &ProfileDraft) -> ArgvPreview {
    emulation.preview(draft)
}

/// Splits arguments typed as one string with shell-word rules.
pub fn args_split(text: &str) -> Result<Vec<String>, CommandError> {
    EmulationService::split_args(text).map_err(report)
}

/// Every platform, with its settings.
pub async fn emulation_platforms(
    emulation: &EmulationService,
) -> Result<Vec<PlatformView>, CommandError> {
    emulation.platforms().await.map_err(report)
}

/// Changes a platform's settings.
pub async fn platform_settings_set(
    emulation: &EmulationService,
    settings: PlatformSettings,
) -> Result<PlatformView, CommandError> {
    crate::permissions::enforce("platform_settings_set", serde_json::Value::default)?;
    emulation
        .set_platform_settings(settings)
        .await
        .map_err(report)
}

/// Starts detecting emulators in standard locations and, if given, a
/// folder the user chose (an absolute path). Results arrive as
/// `emulationDetectChanged`.
pub async fn emulation_detect_start(
    emulation: &EmulationService,
    folder: Option<String>,
) -> Result<DetectJob, CommandError> {
    crate::permissions::enforce("emulation_detect_start", serde_json::Value::default)?;
    let folder = folder.map(std::path::PathBuf::from);
    if folder
        .as_deref()
        .is_some_and(|folder| !folder.is_absolute())
    {
        return Err(refused(caskade_core::tr!("choose a folder")));
    }
    emulation.detect_start(folder).await.map_err(report)
}

/// The most recent detection, e.g. the one the last library scan ran.
pub fn emulation_detect_latest(emulation: &EmulationService) -> Option<DetectJob> {
    emulation.detect_latest()
}

/// Follow a specific scan even after another caller starts a detection.
pub fn emulation_detect_get(emulation: &EmulationService, id: &str) -> Option<DetectJob> {
    emulation.detect_get(id)
}

/// Cancels a detection.
pub fn emulation_detect_cancel(
    emulation: &EmulationService,
    id: &str,
) -> Result<DetectJob, CommandError> {
    crate::permissions::enforce("emulation_detect_cancel", serde_json::Value::default)?;
    emulation.detect_cancel(id).map_err(report)
}

/// Imports the ticked results of the reviewed revision of a detection.
pub async fn emulation_detect_import(
    emulation: &EmulationService,
    id: &str,
    revision: u32,
    keys: &[String],
) -> Result<DetectImport, CommandError> {
    crate::permissions::enforce("emulation_detect_import", serde_json::Value::default)?;
    emulation
        .detect_import(id, revision, keys)
        .await
        .map_err(report)
}

/// An emulated game's emulator, discs, BIOS and whether it can launch.
pub async fn emulation_game(
    emulation: &EmulationService,
    entry_id: &str,
) -> Result<GameEmulation, CommandError> {
    emulation.game(entry_id).await.map_err(report)
}

/// Pins, un-pins or asks for a game's emulator, and sets its arguments.
pub async fn emulation_game_set(
    emulation: &EmulationService,
    entry_id: &str,
    target: EmulatorTarget,
    args: ArgsOverride,
) -> Result<GameEmulation, CommandError> {
    crate::permissions::enforce("emulation_game_set", serde_json::Value::default)?;
    emulation
        .set_game(entry_id, target, args)
        .await
        .map_err(report)
}

/// Per-game Controls at a glance (#215).
pub async fn game_controls_get(
    store: &LibraryStore,
    game_id: &str,
) -> Result<Option<GameControls>, CommandError> {
    store.get_game_controls(game_id).await.map_err(report)
}

/// Saves or clears per-game Controls at a glance (#215).
pub async fn game_controls_set(
    store: &LibraryStore,
    bus: &Bus,
    game_id: String,
    controls: GameControls,
) -> Result<Option<GameControls>, CommandError> {
    crate::permissions::enforce("game_controls_set", serde_json::Value::default)?;
    let saved = store
        .set_game_controls(&game_id, &controls)
        .await
        .map_err(report)?;
    bus.emit(Event::LibraryGameUpdated { game_id });
    Ok(saved)
}

/// Per-game Libretro cheats (#216).
pub async fn game_cheats_get(
    store: &LibraryStore,
    game_id: &str,
) -> Result<Option<GameCheats>, CommandError> {
    store.get_game_cheats(game_id).await.map_err(report)
}

/// Imports a Libretro `.cht` file for `game_id` (#216).
pub async fn game_cheats_import(
    store: &LibraryStore,
    bus: &Bus,
    game_id: String,
    path: std::path::PathBuf,
) -> Result<GameCheats, CommandError> {
    crate::permissions::enforce("game_cheats_import", serde_json::Value::default)?;
    let text = std::fs::read_to_string(&path).map_err(|e| CommandError::from_error(&e))?;
    let cheats = parse_cht(&text);
    let source_name = path.file_name().and_then(|s| s.to_str()).map(str::to_owned);
    let set = GameCheats {
        source_name,
        cheats,
    };
    store
        .set_game_cheats(&game_id, &set)
        .await
        .map_err(report)?;
    bus.emit(Event::LibraryGameUpdated { game_id });
    Ok(set)
}

/// Saves toggled cheat states or clears cheats for `game_id` (#216).
pub async fn game_cheats_set(
    store: &LibraryStore,
    bus: &Bus,
    game_id: String,
    cheats: GameCheats,
) -> Result<Option<GameCheats>, CommandError> {
    crate::permissions::enforce("game_cheats_set", serde_json::Value::default)?;
    let saved = store
        .set_game_cheats(&game_id, &cheats)
        .await
        .map_err(report)?;
    bus.emit(Event::LibraryGameUpdated { game_id });
    Ok(saved)
}

/// Reads a per-system or per-game controller remap (#214).
pub async fn controller_remap_get(
    store: &LibraryStore,
    scope_key: &str,
) -> Result<Option<ControllerRemap>, CommandError> {
    store.get_controller_remap(scope_key).await.map_err(report)
}

/// Saves a per-system or per-game controller remap (#214).
pub async fn controller_remap_set(
    store: &LibraryStore,
    remap: ControllerRemap,
) -> Result<Option<ControllerRemap>, CommandError> {
    crate::permissions::enforce("controller_remap_set", serde_json::Value::default)?;
    store.set_controller_remap(&remap).await.map_err(report)
}

/// Resets a stored per-system or per-game controller remap (#214).
pub async fn controller_remap_reset(
    store: &LibraryStore,
    scope_key: &str,
) -> Result<(), CommandError> {
    crate::permissions::enforce("controller_remap_reset", serde_json::Value::default)?;
    store
        .delete_controller_remap(scope_key)
        .await
        .map_err(report)
}

/// Runs read-only offline DAT verification for `platform_id` against `dat_path` (#218).
pub async fn emulation_dat_verify(
    store: &LibraryStore,
    platform_id: String,
    dat_path: std::path::PathBuf,
    rom_paths: Vec<std::path::PathBuf>,
) -> Result<DatVerificationReport, CommandError> {
    crate::permissions::enforce("emulation_dat_verify", serde_json::Value::default)?;
    let pid = platform_id.clone();
    let report_res = tokio::task::spawn_blocking(move || {
        verify_platform_with_dat(&pid, &dat_path, &rom_paths, None)
    })
    .await
    .map_err(|e| report(caskade_core::Error::Invalid(e.to_string())))?
    .map_err(report)?;
    store
        .save_dat_verification(&report_res)
        .await
        .map_err(report)?;
    Ok(report_res)
}

/// Lists stored offline DAT verification reports (#218).
pub async fn emulation_dat_list(
    store: &LibraryStore,
) -> Result<Vec<DatVerificationReport>, CommandError> {
    store.list_dat_verifications().await.map_err(report)
}

#[cfg(test)]
#[path = "emulation_tests.rs"]
mod tests;
