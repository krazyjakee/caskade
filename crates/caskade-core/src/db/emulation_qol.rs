//! SQLite persistence for Emulation QoL tables (#214, #215, #216, #218):
//! - `game_controls`: per-game button annotations & combos (synced, backed up)
//! - `game_cheats`: per-game Libretro `.cht` cheats (synced, backed up)
//! - `controller_remaps`: device-local per-system & per-game RetroArch remaps
//! - `dat_verifications`: local cached read-only DAT verification reports

use super::LibraryStore;
use crate::Result;
use crate::emulation::{ControllerRemap, DatVerificationReport, GameCheats, GameControls};

impl LibraryStore {
    /// Returns per-game Controls at a glance (#215), or `None` if unset.
    pub async fn get_game_controls(&self, game_id: &str) -> Result<Option<GameControls>> {
        let row: Option<(String,)> =
            sqlx::query_as("SELECT record_json FROM game_controls WHERE game_id = ?")
                .bind(game_id)
                .fetch_optional(&self.pool)
                .await?;
        match row {
            Some((raw,)) => Ok(Some(serde_json::from_str(&raw)?)),
            None => Ok(None),
        }
    }

    /// Saves or clears per-game Controls at a glance (#215).
    pub async fn set_game_controls(
        &self,
        game_id: &str,
        controls: &GameControls,
    ) -> Result<Option<GameControls>> {
        if controls.is_empty() {
            sqlx::query("DELETE FROM game_controls WHERE game_id = ?")
                .bind(game_id)
                .execute(&self.pool)
                .await?;
            return Ok(None);
        }
        let json = serde_json::to_string(controls)?;
        let now_ms = crate::now_ms();
        sqlx::query(
            "INSERT INTO game_controls (game_id, record_json, updated_at_ms)
             VALUES (?, ?, ?)
             ON CONFLICT(game_id) DO UPDATE SET
                 record_json = excluded.record_json,
                 updated_at_ms = excluded.updated_at_ms",
        )
        .bind(game_id)
        .bind(&json)
        .bind(now_ms)
        .execute(&self.pool)
        .await?;
        Ok(Some(controls.clone()))
    }

    /// Returns per-game Libretro cheats (#216), or `None` if none attached.
    pub async fn get_game_cheats(&self, game_id: &str) -> Result<Option<GameCheats>> {
        let row: Option<(String,)> =
            sqlx::query_as("SELECT record_json FROM game_cheats WHERE game_id = ?")
                .bind(game_id)
                .fetch_optional(&self.pool)
                .await?;
        match row {
            Some((raw,)) => Ok(Some(serde_json::from_str(&raw)?)),
            None => Ok(None),
        }
    }

    /// Saves or clears per-game Libretro cheats (#216).
    pub async fn set_game_cheats(
        &self,
        game_id: &str,
        cheats: &GameCheats,
    ) -> Result<Option<GameCheats>> {
        if cheats.cheats.is_empty() {
            sqlx::query("DELETE FROM game_cheats WHERE game_id = ?")
                .bind(game_id)
                .execute(&self.pool)
                .await?;
            return Ok(None);
        }
        let json = serde_json::to_string(cheats)?;
        let now_ms = crate::now_ms();
        sqlx::query(
            "INSERT INTO game_cheats (game_id, record_json, updated_at_ms)
             VALUES (?, ?, ?)
             ON CONFLICT(game_id) DO UPDATE SET
                 record_json = excluded.record_json,
                 updated_at_ms = excluded.updated_at_ms",
        )
        .bind(game_id)
        .bind(&json)
        .bind(now_ms)
        .execute(&self.pool)
        .await?;
        Ok(Some(cheats.clone()))
    }

    /// Returns the controller remap for `scope_key` (`system:<platform>` or
    /// `game:<game_id>`) (#214).
    pub async fn get_controller_remap(&self, scope_key: &str) -> Result<Option<ControllerRemap>> {
        let row: Option<(String,)> =
            sqlx::query_as("SELECT record_json FROM controller_remaps WHERE scope_key = ?")
                .bind(scope_key)
                .fetch_optional(&self.pool)
                .await?;
        match row {
            Some((raw,)) => Ok(Some(serde_json::from_str(&raw)?)),
            None => Ok(None),
        }
    }

    /// Saves or resets a per-system or per-game controller remap (#214).
    pub async fn set_controller_remap(
        &self,
        remap: &ControllerRemap,
    ) -> Result<Option<ControllerRemap>> {
        if remap.mappings.is_empty() {
            sqlx::query("DELETE FROM controller_remaps WHERE scope_key = ?")
                .bind(&remap.scope_key)
                .execute(&self.pool)
                .await?;
            return Ok(None);
        }
        let json = serde_json::to_string(remap)?;
        let now_ms = crate::now_ms();
        sqlx::query(
            "INSERT INTO controller_remaps (scope_key, platform_id, game_id, record_json, updated_at_ms)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(scope_key) DO UPDATE SET
                 platform_id = excluded.platform_id,
                 game_id = excluded.game_id,
                 record_json = excluded.record_json,
                 updated_at_ms = excluded.updated_at_ms",
        )
        .bind(&remap.scope_key)
        .bind(&remap.platform_id)
        .bind(&remap.game_id)
        .bind(&json)
        .bind(now_ms)
        .execute(&self.pool)
        .await?;
        Ok(Some(remap.clone()))
    }

    /// Deletes a stored controller remap (#214).
    pub async fn delete_controller_remap(&self, scope_key: &str) -> Result<()> {
        sqlx::query("DELETE FROM controller_remaps WHERE scope_key = ?")
            .bind(scope_key)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Saves a platform's latest DAT verification report (#218).
    pub async fn save_dat_verification(&self, report: &DatVerificationReport) -> Result<()> {
        let json = serde_json::to_string(report)?;
        let now_ms = crate::now_ms();
        sqlx::query(
            "INSERT INTO dat_verifications (platform_id, dat_path, dat_name, record_json, updated_at_ms)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(platform_id) DO UPDATE SET
                 dat_path = excluded.dat_path,
                 dat_name = excluded.dat_name,
                 record_json = excluded.record_json,
                 updated_at_ms = excluded.updated_at_ms",
        )
        .bind(&report.platform_id)
        .bind(&report.dat_path)
        .bind(&report.dat_name)
        .bind(&json)
        .bind(now_ms)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Returns the stored DAT verification report for `platform_id` (#218).
    pub async fn get_dat_verification(
        &self,
        platform_id: &str,
    ) -> Result<Option<DatVerificationReport>> {
        let row: Option<(String,)> =
            sqlx::query_as("SELECT record_json FROM dat_verifications WHERE platform_id = ?")
                .bind(platform_id)
                .fetch_optional(&self.pool)
                .await?;
        match row {
            Some((raw,)) => Ok(Some(serde_json::from_str(&raw)?)),
            None => Ok(None),
        }
    }

    /// Lists all platforms' stored DAT verification reports (#218).
    pub async fn list_dat_verifications(&self) -> Result<Vec<DatVerificationReport>> {
        let rows: Vec<(String,)> =
            sqlx::query_as("SELECT record_json FROM dat_verifications ORDER BY platform_id")
                .fetch_all(&self.pool)
                .await?;
        let mut out = Vec::with_capacity(rows.len());
        for (raw,) in rows {
            if let Ok(report) = serde_json::from_str(&raw) {
                out.push(report);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emulation::{CheatEntry, ControlBinding, ControlCombo, PadLayout};
    use crate::model::Game;
    use std::collections::BTreeMap;

    #[tokio::test]
    async fn emulation_qol_tables_round_trip() {
        let store = LibraryStore::in_memory().await.unwrap();
        let mut game = Game::new("Super Mario World");
        game.id = "g-smw".into();
        store.upsert_game(&game).await.unwrap();

        // Controls (#215)
        let controls = GameControls {
            layout: PadLayout::Snes,
            buttons: vec![ControlBinding {
                button: "b".into(),
                label: "Jump".into(),
            }],
            combos: vec![ControlCombo {
                sequence: "Hold Y + B".into(),
                description: "Running Jump".into(),
            }],
        };
        store.set_game_controls("g-smw", &controls).await.unwrap();
        assert_eq!(
            store.get_game_controls("g-smw").await.unwrap(),
            Some(controls)
        );

        // Cheats (#216)
        let cheats = GameCheats {
            source_name: Some("smw.cht".into()),
            cheats: vec![CheatEntry {
                index: 0,
                description: "Infinite Lives".into(),
                code: "7E0DBE09".into(),
                enabled: true,
            }],
        };
        store.set_game_cheats("g-smw", &cheats).await.unwrap();
        assert_eq!(store.get_game_cheats("g-smw").await.unwrap(), Some(cheats));

        // Controller remap (#214)
        let remap = ControllerRemap {
            scope_key: ControllerRemap::game_key("g-smw"),
            platform_id: "nintendo_snes".into(),
            game_id: Some("g-smw".into()),
            mappings: BTreeMap::from([("a".into(), "b".into())]),
        };
        store.set_controller_remap(&remap).await.unwrap();
        assert_eq!(
            store
                .get_controller_remap(&ControllerRemap::game_key("g-smw"))
                .await
                .unwrap(),
            Some(remap)
        );
        store
            .delete_controller_remap(&ControllerRemap::game_key("g-smw"))
            .await
            .unwrap();
        assert!(
            store
                .get_controller_remap(&ControllerRemap::game_key("g-smw"))
                .await
                .unwrap()
                .is_none()
        );
    }
}
