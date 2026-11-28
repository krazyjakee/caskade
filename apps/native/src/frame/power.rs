//! System power menu in the top bar and console top bar (#196): Sleep,
//! Restart, Shut down, and Exit Caskade, fully operable by gamepad, keyboard,
//! and mouse. Destructive actions (and Sleep while a game is running) ask for
//! confirmation first and name the consequence.

use caskade_core::error::ErrorReport;
use caskade_ui_data::power::{Power, PowerAction, PowerCapabilities};
use caskade_ui_i18n::{t, tp};
use dioxus_native::prelude::keyboard_types::{Key, NamedKey};
use dioxus_native::prelude::*;

use crate::data::change;
use crate::ui::icons::{LOG_OUT, MOON, POWER, ROTATE_CW};
use crate::ui::interact::{Keys, use_interaction};
use crate::ui::popover::use_trigger;
use crate::ui::{
    Anchor, ConfirmDialog, FailureNotice, Menu, MenuEntry, MenuItem, NoticeVariant, Svg,
};

/// The app's power controls: a test's fake backend, else the running app's.
pub fn use_power() -> Option<Power> {
    try_use_context::<Power>().or_else(|| crate::shell::services().map(Power::of))
}

fn confirm_title(action: PowerAction) -> String {
    match action {
        PowerAction::Sleep => t!("Put this device to sleep?"),
        PowerAction::Reboot => t!("Restart this device?"),
        PowerAction::Shutdown => t!("Shut down this device?"),
    }
}

fn confirm_label(action: PowerAction) -> String {
    match action {
        PowerAction::Sleep => tp!("power action", "Sleep"),
        PowerAction::Reboot => tp!("power action", "Restart"),
        PowerAction::Shutdown => tp!("power action", "Shut down"),
    }
}

fn pending_label(action: PowerAction) -> String {
    match action {
        PowerAction::Sleep => t!("Sleeping…"),
        PowerAction::Reboot => t!("Restarting…"),
        PowerAction::Shutdown => t!("Shutting down…"),
    }
}

fn confirm_body(action: PowerAction, playing: bool) -> String {
    if playing {
        match action {
            PowerAction::Sleep => t!(
                "A game is running. Putting this device to sleep may interrupt it, and unsaved progress could be lost."
            ),
            PowerAction::Reboot => t!(
                "A game is running. Restarting closes everything now, and unsaved progress will be lost."
            ),
            PowerAction::Shutdown => t!(
                "A game is running. Shutting down closes everything now, and unsaved progress will be lost."
            ),
        }
    } else {
        match action {
            PowerAction::Sleep => t!("This device will go to sleep."),
            PowerAction::Reboot => {
                t!("This device will close open apps and restart immediately.")
            }
            PowerAction::Shutdown => {
                t!("This device will close open apps and shut down immediately.")
            }
        }
    }
}

/// The power button in the desktop and console top bars.
#[component]
pub fn PowerMenu() -> Element {
    let power = use_power();
    let running = crate::data::use_running_count();
    let playing = match &*running.read() {
        Some(Ok(count)) => *count > 0,
        _ => false,
    };
    let caps = use_resource(move || {
        let power = power.clone();
        async move {
            match power {
                Some(power) => change(async move { Ok(power.capabilities().await) })
                    .await
                    .unwrap_or_default(),
                None => PowerCapabilities::default(),
            }
        }
    });
    let capabilities = caps.read().as_ref().copied().unwrap_or_default();

    let trigger = use_trigger();
    let interaction = use_interaction();
    let mut open = use_signal(|| None::<Anchor>);
    let mut confirming = use_signal(|| None::<PowerAction>);
    let mut pending = use_signal(|| false);
    let mut failure = use_signal(|| None::<ErrorReport>);

    let mut show = move || {
        if let Some(anchor) = trigger.anchor() {
            open.set(Some(anchor));
        }
    };

    let mut run_power = {
        let power = use_power();
        move |action: PowerAction| {
            let Some(power) = power.clone() else {
                return;
            };
            pending.set(true);
            failure.set(None);
            spawn(async move {
                let result = change(async move { power.perform(action).await }).await;
                pending.set(false);
                match result {
                    Ok(()) => confirming.set(None),
                    Err(error) => {
                        failure.set(Some(error));
                        if confirming.peek().is_none() {
                            confirming.set(Some(action));
                        }
                    }
                }
            });
        }
    };

    let mut items = Vec::new();
    if capabilities.sleep {
        items.push(MenuEntry::Item(MenuItem {
            icon: Some(MOON),
            ..MenuItem::new(
                "sleep",
                if playing {
                    tp!("power action", "Sleep…")
                } else {
                    tp!("power action", "Sleep")
                },
            )
        }));
    }
    if capabilities.reboot {
        items.push(MenuEntry::Item(MenuItem {
            icon: Some(ROTATE_CW),
            ..MenuItem::new("reboot", tp!("power action", "Restart…"))
        }));
    }
    if capabilities.shutdown {
        items.push(MenuEntry::Item(MenuItem {
            icon: Some(POWER),
            danger: true,
            ..MenuItem::new("shutdown", tp!("power action", "Shut down…"))
        }));
    }
    if !items.is_empty() {
        items.push(MenuEntry::Separator);
    }
    items.push(MenuEntry::Item(MenuItem {
        icon: Some(LOG_OUT),
        ..MenuItem::new("exit", t!("Exit Caskade"))
    }));

    rsx! {
        button {
            r#type: "button",
            "data-part": "power",
            "data-spatial": "focusable",
            "aria-haspopup": "menu",
            "aria-expanded": if open().is_some() { "true" } else { "false" },
            "aria-label": tp!("power menu", "Power"),
            "data-hovered": interaction.hovered(),
            "data-focus-visible": interaction.ring(),
            class: "grid size-8 place-items-center rounded-control text-fg-muted transition-colors duration-(--cs-motion-duration-fast) hover:bg-surface-hover hover:text-fg data-focus-visible:focus-ring",
            onmounted: move |event| trigger.mounted(event),
            onfocus: move |_| interaction.focus(),
            onblur: move |_| interaction.blur(),
            onmouseenter: move |_| interaction.enter(),
            onmouseleave: move |_| interaction.leave(),
            onclick: move |_| show(),
            onkeydown: move |event: KeyboardEvent| {
                if event.key() == Key::Named(NamedKey::ArrowDown) {
                    event.prevent_default();
                    show();
                } else {
                    interaction.key_down(&event, Keys::EnterAndSpace, show);
                }
            },
            onkeyup: move |event| interaction.key_up(&event, show),
            Svg { icon: POWER, class: "size-4", stroke_width: 1.75 }
        }
        if let Some(anchor) = open() {
            Menu {
                anchor,
                items,
                label: tp!("power menu", "Power"),
                return_to: trigger.node(),
                on_close: move |_| open.set(None),
                on_action: {
                    let mut run_power = run_power.clone();
                    move |id: String| {
                        open.set(None);
                        failure.set(None);
                        match id.as_str() {
                            "sleep" if !playing => run_power(PowerAction::Sleep),
                            "sleep" => confirming.set(Some(PowerAction::Sleep)),
                            "reboot" => confirming.set(Some(PowerAction::Reboot)),
                            "shutdown" => confirming.set(Some(PowerAction::Shutdown)),
                            "exit" => crate::launch::ask(crate::launch::Request::Close),
                            _ => {}
                        }
                    }
                },
            }
        }
        if let Some(action) = confirming() {
            ConfirmDialog {
                title: confirm_title(action),
                confirm_label: confirm_label(action),
                pending_label: Some(pending_label(action)),
                pending: pending(),
                on_confirm: move |_| run_power(action),
                on_close: move |_| {
                    confirming.set(None);
                    failure.set(None);
                },
                p { class: "text-sm text-fg-muted", {confirm_body(action, playing)} }
                if let Some(report) = failure() {
                    FailureNotice { error: report, variant: NoticeVariant::Inline }
                }
            }
        }
    }
}
