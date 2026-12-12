//! Set up from another device (#242, #276): pair with a Caskade on this
//! network (or by a pairing link), then bring its library over in the first
//! sync: games, accounts with their PINs, collections, play history and the
//! settings that sync. This device's own folders, emulators and hardware
//! settings are asked for next, as on any first start. Nothing here needs
//! the internet. After the folder question, the games that device has
//! installed and that run here can be copied over the local network:
//! nothing copies until chosen, each chosen game becomes a copy job in
//! Activity (#233), and setup goes on while they arrive.

use caskade_core::error::ErrorReport;
use caskade_core::transfer::Shortage;
use caskade_ui_data::sync::SetupCopies;
use caskade_ui_data::sync::{DeviceSync, IdentityStatus};
use caskade_ui_i18n::{format, t, tn};
use dioxus_native::prelude::*;
use std::collections::BTreeSet;

use super::{Continue, StepHeading};
use crate::data::change;
use crate::settings::use_device_sync;
use crate::ui::icons::{CIRCLE_CHECK, HARD_DRIVE, LINK_2};
use crate::ui::{
    Button, ButtonVariant, Checkbox, DeviceIcon, FailureNotice, NoticeVariant, Svg, TextField,
};

/// What a pairing link looks like, as the field's hint.
const LINK_PLACEHOLDER: &str = "caskade://pair?…";

fn unavailable() -> ErrorReport {
    ErrorReport::from(t!(
        "This part of Caskade didn't start this session. Restarting Caskade may fix it."
    ))
}

/// A previous success does not confirm the refresh just requested.
fn refreshed(before: Option<i64>, after: Option<i64>, running: bool, failed: bool) -> bool {
    !running && !failed && after.is_some() && before != after
}

/// Pairs with the other device and waits for its library; the pairing's
/// codes come up in the pairing host beside it.
#[component]
pub fn DeviceStep(selected: Signal<Option<String>>, on_next: EventHandler<()>) -> Element {
    let devices = use_device_sync();
    let pairing = crate::flows::pairing::use_pairing();
    rsx! {
        if let Some(devices) = devices {
            FromDevice { devices, selected, on_next }
        } else {
            FailureNotice { error:unavailable(), variant:NoticeVariant::Inline }
        }
        // The codes to compare: the app's own host isn't shown during setup.
        if let Some(pairing) = pairing {
            crate::flows::pairing::PairingHost { pairing }
        }
    }
}

#[component]
fn FromDevice(
    devices: DeviceSync,
    mut selected: Signal<Option<String>>,
    on_next: EventHandler<()>,
) -> Element {
    let mut pairing = use_signal(|| false);
    let mut pair_error = use_signal(|| None::<ErrorReport>);
    let mut accepting = use_signal(|| false);
    let mut accept_error = use_signal(|| None::<ErrorReport>);
    let mut link = use_signal(String::new);
    let shown = crate::settings::use_device_status(&devices);
    let mut poke = shown.poke;
    let mut before = use_signal(|| None::<i64>);
    let mut attempt = use_signal(|| 0u64);
    let mut request_error = use_signal(|| None::<String>);
    let refresh = {
        let devices = devices.clone();
        move |id: String, last| {
            selected.set(Some(id.clone()));
            before.set(last);
            request_error.set(None);
            let generation = *attempt.peek() + 1;
            attempt.set(generation);
            let sync = devices.clone();
            spawn(async move {
                let result = change(async move { sync.sync_now(&id).await }).await;
                if *attempt.peek() != generation {
                    return;
                }
                *poke.write() += 1;
                if let Err(report) = result {
                    request_error.set(Some(report.summary));
                    return;
                }
                crate::data::sleep(std::time::Duration::from_secs(60)).await;
                if *attempt.peek() == generation {
                    request_error.set(Some(t!(
                        "Sync is taking longer than expected. Try again or choose another device."
                    )));
                }
            });
        }
    };
    let current = match (shown.status)() {
        None => return rsx! { p {role:"status",{t!("Getting this device ready to pair…")}} },
        Some(Err(report)) => {
            return rsx! {
                FailureNotice { error:report, variant:NoticeVariant::Inline }
                Button {on_press:move |_|*poke.write()+=1,{t!("Try again")}}
            };
        }
        Some(Ok(value)) => value,
    };
    match current.this_device.identity {
        IdentityStatus::Ready => {}
        IdentityStatus::Starting => {
            return rsx! {p {role:"status",{t!("Getting this device ready to pair…")}}};
        }
        _ => return rsx! {crate::settings::IdentityNotice {devices}},
    }
    if let Some(id) = selected() {
        let Some(source) = current.devices.iter().find(|peer| peer.id == id).cloned() else {
            return rsx! {
                p {role:"alert",{t!("The selected device is no longer paired.")}}
                Button { on_press:move |_|selected.set(None), {t!("Choose another device")} }
            };
        };
        let name = source.name.clone();
        let done = refreshed(
            before(),
            source.last_sync_ms,
            source.syncing,
            source.sync_error.is_some(),
        );
        let error = if done {
            None
        } else {
            request_error().or_else(|| source.sync_error.clone().filter(|_| !source.syncing))
        };
        let (title, description) = if let Some(reason) = &error {
            (t!("Sync needs attention"), reason.clone())
        } else if done {
            (
                t!("Your library is here"),
                t!(
                    "Games, accounts, collections and play history came from {name}. Next, set up what belongs to this device: its folders, emulators and how it starts.",
                    name = name
                ),
            )
        } else {
            (
                t!("Bringing your library from {name}", name = name),
                t!("This takes a moment on the same network, with or without the internet."),
            )
        };
        return rsx! {
            section {
                "data-part": "from-device",
                "data-status": if done { "synced" } else if error.is_some() {"failed"} else { "syncing" },
                StepHeading { title, description }
                div { class: "flex flex-col items-center gap-4",
                    if done {
                        Svg { icon: CIRCLE_CHECK, class: "size-10 text-success" }
                    } else if error.is_none() {
                        p { role: "status", class: "text-sm text-fg-muted",
                            {t!("Syncing with {name}…", name = name)}
                        }
                    }
                    if error.is_some() {
                        Button { on_press:{
                            let mut retry=refresh.clone();
                            move |_| retry(id.clone(),source.last_sync_ms)
                        },{t!("Try again")} }
                        if source.last_sync_ms.is_some() {
                            Button {on_press:move |_|on_next.call(()),{t!("Use the last synced library")}}
                        }
                    }
                    Button { on_press:move |_|selected.set(None), {t!("Choose another device")} }
                    Button {
                        id: "onboarding-device-continue",
                        variant: ButtonVariant::Primary,
                        "data-focus-default": "true",
                        "data-spatial": "focusable",
                        disabled: !done,
                        on_press: move |_| on_next.call(()),
                        {t!("Continue")}
                    }
                }
            }
        };
    }

    let pair = {
        let devices = devices.clone();
        move |id: String| {
            let devices = devices.clone();
            pairing.set(true);
            pair_error.set(None);
            spawn(async move {
                let start = devices.clone();
                let result = change(async move { start.pair_nearby(&id).await }).await;
                pairing.set(false);
                if let Err(report) = result {
                    pair_error.set(Some(report));
                }
                *poke.write() += 1;
            });
        }
    };
    let mut accept = {
        let devices = devices.clone();
        move || {
            let value = link().trim().to_owned();
            if value.is_empty() || accepting() {
                return;
            }
            let devices = devices.clone();
            accepting.set(true);
            accept_error.set(None);
            spawn(async move {
                let start = devices.clone();
                let result = change(async move { start.accept_pairing_link(&value).await }).await;
                accepting.set(false);
                if let Err(report) = result {
                    accept_error.set(Some(report));
                }
                *poke.write() += 1;
            });
        }
    };
    let failure = pair_error().or_else(|| accept_error.cloned());
    let nearby: Vec<_> = current
        .nearby
        .iter()
        .enumerate()
        .map(|(index, device)| (index, device.clone(), device.id.clone()))
        .collect();
    rsx! {
        section { "data-part": "from-device", "data-status": "pairing",
            StepHeading {
                title: t!("Set up from another device"),
                description: t!("Open Caskade on the device you already use, on the same network. Pair with it here and compare the codes both show."),
            }
            div { class: "flex flex-col gap-6",
                for peer in current.devices {
                    Button {key:"{peer.id}", on_press: {
                        let mut refresh=refresh.clone();
                        move |_| refresh(peer.id.clone(),peer.last_sync_ms)
                    }, {t!("Sync from {name}", name=peer.name)} }
                }
                div {
                    h2 { class: "mb-2 text-sm font-semibold", {t!("Nearby")} }
                    if current.nearby.is_empty() {
                        p { role: "status", class: "text-sm text-fg-muted",
                            {t!("Looking for Caskade on this network…")}
                        }
                    } else {
                        ul { "aria-label": t!("Nearby devices"), class: "flex flex-col gap-2",
                            for (index, device, id) in nearby {
                                li {
                                    key: "{device.id}",
                                    class: "flex items-center justify-between gap-3 rounded-control border border-border p-3",
                                    span { class: "flex items-center gap-3",
                                        DeviceIcon { kind: device.kind, class: "size-5 text-fg-muted" }
                                        span { class: "font-medium", "{device.name}" }
                                    }
                                    Button {
                                        id: "onboarding-pair-{index}",
                                        "data-spatial": "focusable",
                                        "data-focus-default": (index == 0).then_some("true"),
                                        variant: ButtonVariant::Primary,
                                        disabled: pairing(),
                                        on_press: {
                                            let mut pair = pair.clone();
                                            move |_| pair(id.clone())
                                        },
                                        {t!("Pair")}
                                    }
                                }
                            }
                        }
                    }
                }
                div {
                    h2 { class: "mb-2 text-sm font-semibold", {t!("Or use a pairing link")} }
                    p { class: "mb-2 text-sm text-fg-muted",
                        {t!("On the other device, open Settings → Devices and copy a pairing link, then paste it here.")}
                    }
                    div { class: "flex items-end gap-2",
                        TextField {
                            id: "onboarding-pairing-link",
                            "aria-label": t!("Pairing link"),
                            placeholder: LINK_PLACEHOLDER.to_owned(),
                            icon: LINK_2,
                            value: link(),
                            on_input: move |text| link.set(text),
                            class: "flex-1",
                        }
                        Button {
                            id: "onboarding-pairing-link-pair",
                            "data-spatial": "focusable",
                            disabled: link().trim().is_empty() || accepting(),
                            on_press: move |_| accept(),
                            {t!("Pair")}
                        }
                    }
                }
                if let Some(report) = failure {
                    FailureNotice { error: report, variant: NoticeVariant::Inline }
                }
            }
        }
    }
}

/// A size as Storage shows it.
fn bytes(value: u64) -> String {
    format::bytes(Some(value))
}

/// The other device's installed games that run here, to copy (#276).
#[component]
pub fn GamesStep(
    source_id: String,
    mut copying: Signal<bool>,
    mut accepted: Signal<BTreeSet<String>>,
    on_next: EventHandler<()>,
) -> Element {
    const PAGE: usize = 40;
    let mut page = use_signal(|| 0usize);
    let mut games = use_resource(use_reactive!(|source_id| async move {
        let services = crate::shell::services().ok_or_else(unavailable)?;
        change(async move { SetupCopies::load(services, &source_id).await }).await
    }));
    let mut chosen = use_signal(BTreeSet::<String>::new);
    let mut copy_error = use_signal(|| None::<String>);
    let data = games.read();
    let result = match &*data {
        None => return rsx! {p {role:"status",{t!("Looking at what it has…")}}},
        Some(value) => value,
    };
    let blocked = match result {
        Err(error) => Some(error.summary.clone()),
        Ok(batch) => crate::flows::storage::block_reason(&batch.root, &Default::default()),
    };
    if let Some(reason) = blocked {
        return rsx! {
            p {role:"alert",class:"text-sm text-danger","{reason}"}
            Button { on_press: move |_|games.restart(),{t!("Try again")} }
            Continue { on_press: move |_|on_next.call(()),label:t!("Continue without copying") }
        };
    }
    let Ok(batch) = result else { return rsx! {} };
    let name = batch.name.clone();
    let list = &batch.games;
    if list.is_empty() {
        return rsx! {
            section { "data-part": "question", "data-question": "games",
                StepHeading {
                    title: t!("Games from {name}", name = name),
                    description: t!(
                        "{name} has no installed games that can be copied to this device. Install games here as usual.",
                        name = name
                    ),
                }
                Continue { on_press: move |_| on_next.call(()) }
            }
        };
    }

    let picked = chosen.read();
    let queued = accepted.read();
    let count = picked.len();
    let mut unknown = false;
    let mut needed = 0u64;
    for game in list.iter().filter(|game| picked.contains(&game.game_id)) {
        match game.size_bytes {
            Some(n) => needed = needed.saturating_add(n),
            None => unknown = true,
        }
    }
    let shortage = batch.space.shortage(needed, 0);
    let fits = shortage.is_none();
    let space = match shortage {
        Some(Shortage::Cache(n)) => t!(
            "The transfer cache needs {more} more space.",
            more = bytes(n)
        ),
        Some(Shortage::Destination(n)) => {
            t!("The games folder needs {more} more space.", more = bytes(n))
        }
        Some(Shortage::Shared(n)) => t!(
            "The games folder and transfer cache share a disk that needs {more} more space.",
            more = bytes(n)
        ),
        None if unknown || batch.space.destination.is_none() || batch.space.cache.is_none() => {
            t!("Space needed is uncertain. Caskade checks again before each transfer.")
        }
        None => t!(
            "{neededText} chosen, {freeText} free here",
            neededText = bytes(needed),
            freeText = bytes(batch.space.destination.unwrap_or_default())
        ),
    };
    let root_id = batch.root.root.id.clone();
    let copy = move || {
        if *copying.peek() {
            return;
        }
        let Some(app) = crate::shell::services() else {
            copy_error.set(Some(unavailable().summary));
            return;
        };
        let selection = chosen();
        let Some(Ok(batch)) = &*games.peek() else {
            return;
        };
        let jobs: Vec<_> = batch
            .games
            .iter()
            .filter(|game| selection.contains(&game.game_id))
            .cloned()
            .collect();
        if jobs.is_empty() {
            return;
        }
        let root_id = root_id.clone();
        let source_id = source_id.clone();
        copying.set(true);
        copy_error.set(None);
        spawn(async move {
            for game in jobs {
                let id = game.game_id.clone();
                let title = game.title.clone();
                let (device, root) = (source_id.clone(), root_id.clone());
                if let Err(error) =
                    change(async move { SetupCopies::queue(app, game, device, root).await }).await
                {
                    copying.set(false);
                    copy_error.set(Some(format!("{title} · {}", error.summary)));
                    return;
                }
                chosen.write().remove(&id);
                accepted.write().insert(id);
            }
            copying.set(false);
            on_next.call(());
        });
    };
    let start = page() * PAGE;
    let label = if count == 0 {
        t!("Continue without copying")
    } else {
        tn!("Copy # game", "Copy # games", count)
    };
    rsx! {
        section { "data-part": "question", "data-question": "games",
            StepHeading {
                title: t!("Games from {name}", name = name),
                description: t!("Choose the games to copy here over your network. They copy in the background while you finish setting up. Nothing copies unless you choose it."),
            }
            ul {
                "aria-label": t!("Games to copy"),
                class: "flex max-h-[40vh] flex-col gap-1 overflow-y-auto rounded-panel border border-border-strong bg-surface-raised p-2",
                for game in list.iter().skip(start).take(PAGE) {
                    li {
                        key: "{game.game_id}",
                        "data-part": "device-game",
                        class: "flex items-center justify-between gap-4 rounded-control px-3 py-2",
                        Checkbox {
                            id: "onboarding-copy-{game.game_id}",
                            disabled: copying() || queued.contains(&game.game_id),
                            checked: picked.contains(&game.game_id) || queued.contains(&game.game_id),
                            label: game.title.clone(),
                            on_change: {
                                let id = game.game_id.clone();
                                move |on: bool| {
                                    let mut list = chosen.write();
                                    list.remove(&id);
                                    if on {
                                        list.insert(id.clone());
                                    }
                                }
                            },
                        }
                        span { class: "shrink-0 text-xs text-fg-muted",
                            if queued.contains(&game.game_id) { {t!("Queued")} }
                            {match game.size_bytes {
                                Some(size) => bytes(size),
                                None => t!(note = "A game whose size isn't known", "Size unknown"),
                            }}
                            if game.through_proton {
                                {format!(" · {}", t!("Runs through Proton"))}
                            }
                        }
                    }
                }
            }
            if list.len()>PAGE {
                div {class:"flex items-center gap-4",
                    Button {disabled:start==0,on_press:move |_|*page.write()-=1,{t!("Previous")}}
                    {t!("Page {page} of {pages}",page=page()+1,pages=list.len().div_ceil(PAGE))}
                    Button {disabled:start+PAGE>=list.len(),on_press:move |_|*page.write()+=1,{t!("Next")}}
                }
            }
            p {
                "data-part": "space",
                "data-status": if fits { "fits" } else { "too-big" },
                role: if fits { None } else { Some("alert") },
                class: if fits { "mt-3 flex items-center gap-2 text-sm text-fg-muted" } else { "mt-3 flex items-center gap-2 text-sm text-danger" },
                Svg { icon: HARD_DRIVE, class: "size-4 shrink-0" }
                "{space}"
            }
            if let Some(report) = copy_error() {
                p { role: "alert", class: "mt-3 text-center text-sm text-danger", "{report}" }
                Button { disabled:copying(),on_press:move |_|{
                    page.set(0);
                    chosen.write().clear();
                    copy_error.set(None);
                    games.restart();
                },{t!("Refresh")} }
            }
            Continue {
                on_press: {
                    let mut copy = copy.clone();
                    move |_| {
                        if count == 0 {
                            on_next.call(());
                        } else {
                            copy();
                        }
                    }
                },
                disabled: !fits || copying(),
                label,
            }
            if count > 0 {
                div { class: "mt-3 flex justify-center",
                    Button {
                        id: "onboarding-games-not-now",
                        variant: ButtonVariant::Ghost,
                        disabled: copying(),
                        on_press: move |_| on_next.call(()),
                        {t!("Not now")}
                    }
                }
            }
        }
    }
}

#[test]
fn cached_sync_never_counts_as_a_successful_refresh() {
    assert!(!refreshed(Some(1), Some(1), false, false));
    assert!(!refreshed(Some(1), Some(2), false, true));
    assert!(!refreshed(None, Some(1), true, false));
    assert!(refreshed(Some(1), Some(2), false, false));
}
