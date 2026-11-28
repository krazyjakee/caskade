//! Host OS system power commands (#196): capabilities and Sleep / Restart /
//! Shut down, checked against the signed-in account's permissions.

use caskade_core::power::{PowerAction, PowerCapabilities, PowerControl};

use crate::error::{CommandError, report};

/// Which OS power actions this device supports.
pub async fn power_capabilities(power: &PowerControl) -> PowerCapabilities {
    power.capabilities().await
}

/// Performs an OS power action (`Sleep`, `Reboot`, or `Shutdown`) for the
/// signed-in account.
pub async fn power_perform(power: &PowerControl, action: PowerAction) -> Result<(), CommandError> {
    crate::permissions::enforce("power_perform", serde_json::Value::default)?;
    power.perform(action).await.map_err(report)
}

#[cfg(test)]
#[path = "power_tests.rs"]
mod tests;
