//! Settings → Devices (#231, #105): this device, the paired ones, pairing
//! nearby or by link, syncing now, forgetting, the sync key, and the
//! copies under way, through the app layer's commands. The core refuses
//! what the signed-in account may not do; the panel shows only an admin
//! the controls.

use caskade_app::commands::{copies, remote_play, sync};
use caskade_core::accounts::{AccountRole, AccountService};
use caskade_core::devices::Devices;
use caskade_core::error::ErrorReport;
use caskade_core::remote_play::RemotePlay;
use caskade_core::sync::SyncService;
use caskade_core::transfer::Transfers;

/// The types the panel shows.
pub use caskade_app::commands::copies::{TransferDirection, TransferState, TransferView};
pub use caskade_app::commands::sync::PairingQrInfo;
pub use caskade_core::devices::{
    DeviceKind, DeviceLink, DeviceOs, DevicesStatus, IdentityStatus, NearbyDevice, PairedDevice,
    Pairing as Pair, PairingLinkInfo,
};

type Result<T> = std::result::Result<T, ErrorReport>;

/// What Settings → Devices reads and does, over one app's devices.
#[derive(Clone)]
pub struct DeviceSync {
    devices: Devices,
    sync: Option<SyncService>,
    transfers: Option<Transfers>,
    remote_play: Option<RemotePlay>,
    accounts: AccountService,
}

impl DeviceSync {
    pub fn new(
        devices: Devices,
        sync: Option<SyncService>,
        transfers: Option<Transfers>,
        accounts: AccountService,
    ) -> Self {
        Self {
            devices,
            sync,
            transfers,
            remote_play: None,
            accounts,
        }
    }

    pub fn with_remote_play(mut self, remote_play: RemotePlay) -> Self {
        self.remote_play = Some(remote_play);
        self
    }

    /// The running app's.
    pub fn of(services: &caskade_app::start::Services) -> Self {
        Self::new(
            services.devices.clone(),
            Some(services.sync.clone()),
            services.transfers.clone(),
            services.accounts.clone(),
        )
        .with_remote_play(services.remote_play.clone())
    }

    /// This device, the paired ones, the nearby ones and a pairing under way.
    pub async fn status(&self) -> Result<DevicesStatus> {
        sync::devices_status(&self.devices).await
    }

    pub async fn rename(&self, name: &str) -> Result<()> {
        sync::devices_rename(&self.devices, name).await
    }

    pub async fn set_kind(&self, kind: DeviceKind) -> Result<()> {
        sync::devices_set_kind(&self.devices, kind).await
    }

    /// Syncs with `device_id` now, instead of at the next poll.
    pub async fn sync_now(&self, device_id: &str) -> Result<()> {
        match &self.sync {
            Some(service) => sync::devices_sync_now(service, device_id).await,
            None => Ok(()),
        }
    }

    /// Wakes an offline paired device over Wake-on-LAN (#197).
    pub async fn wake(&self, device_id: &str) -> Result<()> {
        match &self.remote_play {
            Some(play) => remote_play::devices_wake(play, device_id).await,
            None => Err(ErrorReport::from(caskade_core::tr!(
                "Wake-on-LAN isn't available right now."
            ))),
        }
    }

    pub async fn forget(&self, device_id: &str) -> Result<()> {
        sync::devices_forget(&self.devices, device_id).await
    }

    /// Starts pairing with a nearby device: both show the code (the
    /// pairing host asks to confirm it).
    pub async fn pair_nearby(&self, device_id: &str) -> Result<Pair> {
        sync::devices_pair_nearby(&self.devices, device_id).await
    }

    /// A link that pairs another device with this one: once, for ten
    /// minutes.
    pub async fn pairing_link(&self) -> Result<PairingLinkInfo> {
        sync::devices_pairing_link(&self.devices).await
    }

    /// A pairing link as a QR code (an SVG document): once, for ten minutes.
    pub async fn pairing_qr(&self) -> Result<PairingQrInfo> {
        sync::devices_pairing_qr(&self.devices).await
    }

    /// Pairs with the device a pasted link names.
    pub async fn accept_pairing_link(&self, link: &str) -> Result<PairedDevice> {
        sync::devices_accept_pairing_link(&self.devices, link).await
    }

    /// A new sync key, after the keychain lost the old one.
    pub async fn create_identity(&self) -> Result<()> {
        sync::devices_create_identity(&self.devices).await
    }

    /// Reads the keychain again after it didn't answer.
    pub async fn retry_identity(&self) -> Result<()> {
        sync::devices_retry_identity(&self.devices).await
    }

    /// Copies going on to and from this device.
    pub async fn transfers(&self) -> Result<Vec<TransferView>> {
        match &self.transfers {
            Some(transfers) => copies::devices_transfers(transfers, &self.devices).await,
            None => Ok(Vec::new()),
        }
    }

    /// Whether the signed-in account is an admin (or no account exists).
    pub async fn is_admin(&self) -> bool {
        match self.accounts.active().await {
            Ok(Some(account)) => account.role == AccountRole::Admin,
            Ok(None) => self
                .accounts
                .list()
                .await
                .map(|accounts| accounts.is_empty())
                .unwrap_or(false),
            Err(_) => false,
        }
    }

    /// Hears every change to the devices.
    pub fn changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.devices.subscribe()
    }
}

impl PartialEq for DeviceSync {
    /// One set of devices per app: a panel's props don't change with it.
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// The selected peer's offers and the location used for this batch.
pub struct SetupCopies {
    pub name: String,
    pub games: Vec<caskade_core::sync::offers::DeviceGame>,
    pub root: caskade_core::storage::RootSummary,
    pub space: caskade_core::transfer::CopySpace,
}

impl SetupCopies {
    pub async fn load(app: &caskade_app::start::Services, id: &str) -> Result<Self> {
        let unavailable = || {
            ErrorReport::from(caskade_core::tr!(
                "This part of Caskade didn't start this session. Restarting Caskade may fix it."
            ))
        };
        let device = sync::devices_status(&app.devices)
            .await?
            .devices
            .into_iter()
            .find(|peer| peer.id == id)
            .ok_or_else(|| ErrorReport::from(caskade_core::tr!("that device isn't paired")))?;
        let storage = app.storage.as_ref().ok_or_else(unavailable)?;
        let transfers = app.transfers.as_ref().ok_or_else(unavailable)?;
        app.install.as_ref().ok_or_else(unavailable)?;
        let root = caskade_app::commands::storage::storage_list(storage)
            .await?
            .into_iter()
            .find(|row| row.root.is_default)
            .ok_or_else(|| ErrorReport::from(caskade_core::tr!("Location unavailable")))?;
        let space = copies::game_copy_space(&app.store, transfers, &root.root.id).await?;
        let games =
            caskade_app::commands::addon_offers::device_games(&app.store, &app.devices, id).await?;
        Ok(Self {
            name: device.name,
            games,
            root,
            space,
        })
    }

    pub async fn queue(
        app: &caskade_app::start::Services,
        game: caskade_core::sync::offers::DeviceGame,
        device: String,
        root: String,
    ) -> Result<()> {
        let install = app.install.as_ref().ok_or_else(|| {
            ErrorReport::from(caskade_core::tr!(
                "This part of Caskade didn't start this session. Restarting Caskade may fix it."
            ))
        })?;
        copies::game_copy_offer(install, &app.store, &app.devices, &game, device, root)
            .await
            .map(drop)
    }
}
