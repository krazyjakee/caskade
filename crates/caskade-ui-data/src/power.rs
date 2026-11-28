//! Host OS system power controls (#196), through the app layer's commands.
//! Tests substitute a [`FakePowerBackend`] so no test triggers real OS power
//! transitions.

use caskade_app::commands::power;
use caskade_core::error::ErrorReport;
pub use caskade_core::power::{PowerAction, PowerCapabilities, PowerControl};

/// What the shell's power menu reads and performs.
#[derive(Clone)]
pub struct Power {
    control: PowerControl,
}

impl Power {
    pub fn new(control: PowerControl) -> Self {
        Self { control }
    }

    /// The running app's power control service.
    pub fn of(services: &caskade_app::start::Services) -> Self {
        Self::new(services.power.clone())
    }

    /// Which OS power actions this system supports.
    pub async fn capabilities(&self) -> PowerCapabilities {
        power::power_capabilities(&self.control).await
    }

    /// Requests Sleep, Restart, or Shut down through the app layer.
    pub async fn perform(&self, action: PowerAction) -> Result<(), ErrorReport> {
        power::power_perform(&self.control, action).await
    }
}

impl PartialEq for Power {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
