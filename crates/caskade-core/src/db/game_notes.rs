//! Personal per-account, per-game notes (#225): passwords, puzzle clues,
//! reminders, and where you left off. Synced per `(account_id, game_id)` and
//! included in library backups; background refreshes never touch them.

use serde::{Deserialize, Serialize};

use super::LibraryStore;
use crate::{Error, Result};

/// Longest note body accepted (64 KiB UTF-8).
pub const MAX_NOTE_BYTES: usize = 64 * 1024;

/// One account's personal note for a game.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameNote {
    pub account_id: String,
    pub game_id: String,
    pub body: String,
    pub updated_at_ms: i64,
}

impl LibraryStore {
    /// Returns the personal note for `(account_id, game_id)`, or `None` when
    /// none has been saved.
    pub async fn get_game_note(&self, account_id: &str, game_id: &str) -> Result<Option<GameNote>> {
        let row: Option<(String, i64)> = sqlx::query_as(
            "SELECT body, updated_at_ms FROM game_notes WHERE account_id = ? AND game_id = ?",
        )
        .bind(account_id)
        .bind(game_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|(body, updated_at_ms)| GameNote {
            account_id: account_id.to_owned(),
            game_id: game_id.to_owned(),
            body,
            updated_at_ms,
        }))
    }

    /// Saves or clears (when `body` is empty/whitespace-only) the personal note
    /// for `(account_id, game_id)`.
    pub async fn set_game_note(
        &self,
        account_id: &str,
        game_id: &str,
        body: &str,
    ) -> Result<Option<GameNote>> {
        if body.len() > MAX_NOTE_BYTES {
            return Err(Error::Invalid(crate::tr!(
                "Notes can't be longer than 64 KB."
            )));
        }
        let cleaned = body.replace("\r\n", "\n");
        if cleaned.trim().is_empty() {
            sqlx::query("DELETE FROM game_notes WHERE account_id = ? AND game_id = ?")
                .bind(account_id)
                .bind(game_id)
                .execute(&self.pool)
                .await?;
            return Ok(None);
        }
        let now_ms = crate::now_ms();
        sqlx::query(
            "INSERT INTO game_notes (account_id, game_id, body, updated_at_ms)
             VALUES (?, ?, ?, ?)
             ON CONFLICT(account_id, game_id) DO UPDATE SET
                 body = excluded.body,
                 updated_at_ms = excluded.updated_at_ms",
        )
        .bind(account_id)
        .bind(game_id)
        .bind(&cleaned)
        .bind(now_ms)
        .execute(&self.pool)
        .await?;
        Ok(Some(GameNote {
            account_id: account_id.to_owned(),
            game_id: game_id.to_owned(),
            body: cleaned,
            updated_at_ms: now_ms,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::{
        AccountAccess, AccountRole, AccountService, DEFAULT_AVATAR, NewAccount, Permissions,
    };
    use crate::bus::Bus;
    use crate::model::Game;

    #[tokio::test]
    async fn game_notes_round_trip_per_account_and_clear() {
        let store = LibraryStore::in_memory().await.unwrap();
        let accounts = AccountService::open(store.clone(), Bus::default())
            .await
            .unwrap();
        let admin = accounts.active_id().unwrap();
        accounts.set_pin(&admin, Some("2468".into())).await.unwrap();
        let second = accounts
            .create(NewAccount {
                name: "Player 2".into(),
                avatar: DEFAULT_AVATAR.into(),
                access: AccountAccess {
                    role: AccountRole::Standard,
                    permissions: Permissions::default(),
                    max_age: None,
                    unrated_needs_pin: false,
                },
                pin: None,
            })
            .await
            .unwrap();
        let mut game = Game::new("Chrono Trigger");
        game.id = "g-1".into();
        store.upsert_game(&game).await.unwrap();

        assert!(store.get_game_note(&admin, "g-1").await.unwrap().is_none());

        let saved = store
            .set_game_note(&admin, "g-1", "Password: LARA\r\nCheck 600 AD")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(saved.body, "Password: LARA\nCheck 600 AD");
        assert!(saved.updated_at_ms > 0);

        // Account isolation: second account doesn't see admin's note.
        assert!(
            store
                .get_game_note(&second.id, "g-1")
                .await
                .unwrap()
                .is_none()
        );
        store
            .set_game_note(&second.id, "g-1", "Beat Magus")
            .await
            .unwrap();
        assert_eq!(
            store
                .get_game_note(&admin, "g-1")
                .await
                .unwrap()
                .unwrap()
                .body,
            "Password: LARA\nCheck 600 AD"
        );
        assert_eq!(
            store
                .get_game_note(&second.id, "g-1")
                .await
                .unwrap()
                .unwrap()
                .body,
            "Beat Magus"
        );

        // Whitespace-only clears the note.
        assert!(
            store
                .set_game_note(&admin, "g-1", "   \n  ")
                .await
                .unwrap()
                .is_none()
        );
        assert!(store.get_game_note(&admin, "g-1").await.unwrap().is_none());

        // Over-limit note is rejected.
        let huge = "a".repeat(MAX_NOTE_BYTES + 1);
        assert!(store.set_game_note(&admin, "g-1", &huge).await.is_err());
    }
}
