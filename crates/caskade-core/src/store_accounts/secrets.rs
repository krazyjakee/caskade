//! Store accounts' sign-ins (#165): in the encrypted local secret store under
//! their own service, never RomM's, keyed by store account id. When the store
//! can't be written, a sign-in lasts only this session, in memory. Never in
//! the database, settings, IPC answers, logs or backups.

use super::StoreCredentials;
use crate::{
    Result,
    secrets::{MemorySecrets, SecretStore},
};
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
};

/// The secret store service store accounts' entries are filed under.
pub const SECRET_SERVICE: &str = "dev.caskade.store-accounts";

/// Sign-ins, in `store` when it works and in memory for the session
/// when it doesn't.
#[derive(Clone)]
pub(super) struct Credentials {
    store: Arc<dyn SecretStore>,
    session: MemorySecrets,
    /// Accounts whose sign-in is only in memory.
    session_only: Arc<Mutex<BTreeSet<String>>>,
}

impl Credentials {
    pub fn new(store: Arc<dyn SecretStore>) -> Self {
        Self {
            store,
            session: MemorySecrets::default(),
            session_only: Arc::default(),
        }
    }

    pub fn session_only(&self, account: &str) -> bool {
        crate::lock(&self.session_only).contains(account)
    }

    pub async fn get(&self, account: &str) -> Option<StoreCredentials> {
        let text = if self.session_only(account) {
            self.session.get(account).await.ok().flatten()
        } else {
            match self.store.get(account).await {
                Ok(text) => text,
                Err(error) => {
                    tracing::warn!(%error, "store sign-in not read from the local secret store");
                    self.session.get(account).await.ok().flatten()
                }
            }
        }?;
        serde_json::from_str(&text).ok()
    }

    pub async fn set(&self, account: &str, credentials: &StoreCredentials) -> Result<()> {
        let text = serde_json::to_string(credentials)?;
        match self.store.set(account, &text).await {
            Ok(()) => {
                crate::lock(&self.session_only).remove(account);
                self.session.delete(account).await
            }
            Err(error) => {
                tracing::warn!(%error, "local secret store unavailable: the store sign-in lasts this session only");
                crate::lock(&self.session_only).insert(account.to_owned());
                self.session.set(account, &text).await
            }
        }
    }

    pub async fn delete(&self, account: &str) -> Result<()> {
        crate::lock(&self.session_only).remove(account);
        self.session.delete(account).await?;
        self.store.delete(account).await
    }
}
