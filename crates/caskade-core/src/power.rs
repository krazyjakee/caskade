//! Host OS system power control (#196): sleep, restart, and shut down.
//!
//! All platform calls live behind [`PowerBackend`] so application commands,
//! companion control, and native UI tests run over [`FakePowerBackend`] and
//! never touch the developer's or CI machine's real power state.

use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// An OS-level system power action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PowerAction {
    Sleep,
    Reboot,
    Shutdown,
}

impl PowerAction {
    /// Human-readable lowercase verb for error messages.
    pub fn label(self) -> String {
        match self {
            Self::Sleep => crate::tr!("put this device to sleep"),
            Self::Reboot => crate::tr!("restart this device"),
            Self::Shutdown => crate::tr!("shut down this device"),
        }
    }
}

/// Which OS power actions this host can perform.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PowerCapabilities {
    pub sleep: bool,
    pub reboot: bool,
    pub shutdown: bool,
}

impl PowerCapabilities {
    /// Returns `true` when at least one power action is available.
    pub const fn any(&self) -> bool {
        self.sleep || self.reboot || self.shutdown
    }

    /// Returns `true` when no power action is available.
    pub const fn is_empty(&self) -> bool {
        !self.any()
    }

    /// Returns `true` when `action` is supported.
    pub const fn supports(&self, action: PowerAction) -> bool {
        match action {
            PowerAction::Sleep => self.sleep,
            PowerAction::Reboot => self.reboot,
            PowerAction::Shutdown => self.shutdown,
        }
    }
}

/// Platform implementation of OS power actions.
#[async_trait]
pub trait PowerBackend: Send + Sync {
    async fn capabilities(&self) -> PowerCapabilities;
    async fn perform(&self, action: PowerAction) -> Result<()>;
}

/// System power control service. Cheap to clone.
#[derive(Clone)]
pub struct PowerControl {
    backend: Arc<dyn PowerBackend>,
}

impl PowerControl {
    /// The real OS power backend for this platform.
    pub fn system() -> Self {
        Self {
            backend: Arc::new(SystemPowerBackend),
        }
    }

    /// A custom backend (for tests and private-desktop runs).
    pub fn with_backend(backend: Arc<dyn PowerBackend>) -> Self {
        Self { backend }
    }

    /// Which power actions this device supports.
    pub async fn capabilities(&self) -> PowerCapabilities {
        self.backend.capabilities().await
    }

    /// Performs `action` if supported on this device.
    pub async fn perform(&self, action: PowerAction) -> Result<()> {
        let caps = self.backend.capabilities().await;
        if !caps.supports(action) {
            return Err(Error::Invalid(crate::tr!(
                "Caskade can't {action} on this system",
                action = action.label()
            )));
        }
        self.backend.perform(action).await
    }
}

struct SystemPowerBackend;

#[async_trait]
impl PowerBackend for SystemPowerBackend {
    async fn capabilities(&self) -> PowerCapabilities {
        platform::capabilities().await
    }

    async fn perform(&self, action: PowerAction) -> Result<()> {
        platform::perform(action).await
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use tokio::process::Command;

    use super::{PowerAction, PowerCapabilities};
    use crate::{Error, Result};

    const LOGIND_DEST: &str = "org.freedesktop.login1";
    const LOGIND_PATH: &str = "/org/freedesktop/login1";
    const LOGIND_IFACE: &str = "org.freedesktop.login1.Manager";

    async fn can_logind(method: &str) -> Option<bool> {
        let output = Command::new("busctl")
            .args([
                "--system",
                "call",
                LOGIND_DEST,
                LOGIND_PATH,
                LOGIND_IFACE,
                method,
            ])
            .output()
            .await
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        Some(stdout.contains("\"yes\"") || stdout.contains("\"challenge\""))
    }

    async fn has_systemctl() -> bool {
        Command::new("systemctl")
            .arg("--version")
            .output()
            .await
            .is_ok_and(|out| out.status.success())
    }

    pub(super) async fn capabilities() -> PowerCapabilities {
        let (sleep, reboot, shutdown) = tokio::join!(
            can_logind("CanSuspend"),
            can_logind("CanReboot"),
            can_logind("CanPowerOff"),
        );
        if sleep.is_some() || reboot.is_some() || shutdown.is_some() {
            return PowerCapabilities {
                sleep: sleep.unwrap_or(false),
                reboot: reboot.unwrap_or(false),
                shutdown: shutdown.unwrap_or(false),
            };
        }
        let fallback = has_systemctl().await;
        PowerCapabilities {
            sleep: fallback,
            reboot: fallback,
            shutdown: fallback,
        }
    }

    pub(super) async fn perform(action: PowerAction) -> Result<()> {
        let (logind_method, systemctl_verb) = match action {
            PowerAction::Sleep => ("Suspend", "suspend"),
            PowerAction::Reboot => ("Reboot", "reboot"),
            PowerAction::Shutdown => ("PowerOff", "poweroff"),
        };
        if let Ok(output) = Command::new("busctl")
            .args([
                "--system",
                "call",
                LOGIND_DEST,
                LOGIND_PATH,
                LOGIND_IFACE,
                logind_method,
                "b",
                "false",
            ])
            .output()
            .await
            && output.status.success()
        {
            return Ok(());
        }
        let output = Command::new("systemctl")
            .arg(systemctl_verb)
            .output()
            .await
            .map_err(|error| {
                Error::Invalid(crate::tr!(
                    "couldn't {action}: {reason}",
                    action = action.label(),
                    reason = error.to_string()
                ))
            })?;
        if output.status.success() {
            Ok(())
        } else {
            let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            let reason = if detail.is_empty() {
                crate::tr!("the system refused the request")
            } else {
                detail
            };
            Err(Error::Invalid(crate::tr!(
                "couldn't {action}: {reason}",
                action = action.label(),
                reason = reason
            )))
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use tokio::process::Command;

    use super::{PowerAction, PowerCapabilities};
    use crate::{Error, Result};

    pub(super) async fn capabilities() -> PowerCapabilities {
        PowerCapabilities {
            sleep: true,
            reboot: true,
            shutdown: true,
        }
    }

    pub(super) async fn perform(action: PowerAction) -> Result<()> {
        let mut command = match action {
            PowerAction::Sleep => {
                let mut cmd = Command::new("rundll32.exe");
                cmd.args(["powrprof.dll,SetSuspendState", "0,1,0"]);
                cmd
            }
            PowerAction::Reboot => {
                let mut cmd = Command::new("shutdown.exe");
                cmd.args(["/r", "/t", "0"]);
                cmd
            }
            PowerAction::Shutdown => {
                let mut cmd = Command::new("shutdown.exe");
                cmd.args(["/s", "/t", "0"]);
                cmd
            }
        };
        let output = command.output().await.map_err(|error| {
            Error::Invalid(crate::tr!(
                "couldn't {action}: {reason}",
                action = action.label(),
                reason = error.to_string()
            ))
        })?;
        if output.status.success() {
            Ok(())
        } else {
            let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            let reason = if detail.is_empty() {
                crate::tr!("the system refused the request")
            } else {
                detail
            };
            Err(Error::Invalid(crate::tr!(
                "couldn't {action}: {reason}",
                action = action.label(),
                reason = reason
            )))
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use tokio::process::Command;

    use super::{PowerAction, PowerCapabilities};
    use crate::{Error, Result};

    pub(super) async fn capabilities() -> PowerCapabilities {
        PowerCapabilities {
            sleep: true,
            reboot: true,
            shutdown: true,
        }
    }

    pub(super) async fn perform(action: PowerAction) -> Result<()> {
        let mut command = match action {
            PowerAction::Sleep => {
                let mut cmd = Command::new("pmset");
                cmd.arg("sleepnow");
                cmd
            }
            PowerAction::Reboot => {
                let mut cmd = Command::new("osascript");
                cmd.args(["-e", "tell application \"System Events\" to restart"]);
                cmd
            }
            PowerAction::Shutdown => {
                let mut cmd = Command::new("osascript");
                cmd.args(["-e", "tell application \"System Events\" to shut down"]);
                cmd
            }
        };
        let output = command.output().await.map_err(|error| {
            Error::Invalid(crate::tr!(
                "couldn't {action}: {reason}",
                action = action.label(),
                reason = error.to_string()
            ))
        })?;
        if output.status.success() {
            Ok(())
        } else {
            let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            let reason = if detail.is_empty() {
                crate::tr!("the system refused the request")
            } else {
                detail
            };
            Err(Error::Invalid(crate::tr!(
                "couldn't {action}: {reason}",
                action = action.label(),
                reason = reason
            )))
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
mod platform {
    use super::{PowerAction, PowerCapabilities};
    use crate::{Error, Result};

    pub(super) async fn capabilities() -> PowerCapabilities {
        PowerCapabilities::default()
    }

    pub(super) async fn perform(action: PowerAction) -> Result<()> {
        Err(Error::Invalid(crate::tr!(
            "Caskade can't {action} on this system",
            action = action.label()
        )))
    }
}

/// Test double that records every requested power action without touching the
/// host OS.
#[cfg(any(test, feature = "test-utils"))]
#[derive(Debug, Default)]
pub struct FakePowerBackend {
    capabilities: std::sync::Mutex<PowerCapabilities>,
    fail_with: std::sync::Mutex<Option<String>>,
    actions: std::sync::Mutex<Vec<PowerAction>>,
}

#[cfg(any(test, feature = "test-utils"))]
impl FakePowerBackend {
    pub fn new(capabilities: PowerCapabilities) -> Arc<Self> {
        Arc::new(Self {
            capabilities: std::sync::Mutex::new(capabilities),
            fail_with: std::sync::Mutex::new(None),
            actions: std::sync::Mutex::new(Vec::new()),
        })
    }

    pub fn all() -> Arc<Self> {
        Self::new(PowerCapabilities {
            sleep: true,
            reboot: true,
            shutdown: true,
        })
    }

    pub fn set_capabilities(&self, capabilities: PowerCapabilities) {
        *crate::lock(&self.capabilities) = capabilities;
    }

    pub fn set_failure(&self, reason: Option<String>) {
        *crate::lock(&self.fail_with) = reason;
    }

    pub fn actions(&self) -> Vec<PowerAction> {
        crate::lock(&self.actions).clone()
    }
}

#[cfg(any(test, feature = "test-utils"))]
#[async_trait]
impl PowerBackend for FakePowerBackend {
    async fn capabilities(&self) -> PowerCapabilities {
        *crate::lock(&self.capabilities)
    }

    async fn perform(&self, action: PowerAction) -> Result<()> {
        if let Some(reason) = crate::lock(&self.fail_with).clone() {
            return Err(Error::Invalid(reason));
        }
        crate::lock(&self.actions).push(action);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn perform_records_supported_actions_and_refuses_unsupported() {
        let backend = FakePowerBackend::new(PowerCapabilities {
            sleep: true,
            reboot: false,
            shutdown: true,
        });
        let power = PowerControl::with_backend(backend.clone());

        power.perform(PowerAction::Sleep).await.unwrap();
        power.perform(PowerAction::Shutdown).await.unwrap();
        let err = power.perform(PowerAction::Reboot).await.unwrap_err();
        assert!(err.to_string().contains("restart"), "{err}");
        assert_eq!(
            backend.actions(),
            vec![PowerAction::Sleep, PowerAction::Shutdown]
        );
    }

    #[tokio::test]
    async fn perform_surfaces_backend_error() {
        let backend = FakePowerBackend::all();
        backend.set_failure(Some("policy refused".into()));
        let power = PowerControl::with_backend(backend.clone());

        let err = power.perform(PowerAction::Sleep).await.unwrap_err();
        assert!(err.to_string().contains("policy refused"), "{err}");
        assert!(backend.actions().is_empty());
    }
}
