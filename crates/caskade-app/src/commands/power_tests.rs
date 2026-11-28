use caskade_core::power::{FakePowerBackend, PowerAction, PowerCapabilities, PowerControl};

use super::*;

#[tokio::test]
async fn power_commands_read_capabilities_and_delegate_actions() {
    let backend = FakePowerBackend::new(PowerCapabilities {
        sleep: true,
        reboot: true,
        shutdown: false,
    });
    let power = PowerControl::with_backend(backend.clone());

    assert_eq!(
        power_capabilities(&power).await,
        PowerCapabilities {
            sleep: true,
            reboot: true,
            shutdown: false,
        }
    );

    power_perform(&power, PowerAction::Sleep).await.unwrap();
    power_perform(&power, PowerAction::Reboot).await.unwrap();
    let err = power_perform(&power, PowerAction::Shutdown)
        .await
        .unwrap_err();
    assert!(
        err.summary.contains("shut down")
            || err.detail.as_deref().unwrap_or("").contains("shut down"),
        "{err:?}"
    );
    assert_eq!(
        backend.actions(),
        vec![PowerAction::Sleep, PowerAction::Reboot]
    );
}
