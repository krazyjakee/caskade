//! Integration tests for the six RetroPlay-inspired ecosystem plugins (#227–#232):
//! builds all six for `wasm32-wasip2`, installs them into a real `PluginHost`,
//! and verifies their manifests, permissions, UI trees, actions, and requests.

use caskade_core::{bus::Bus, db::LibraryStore, model::Game, settings::SettingsService};
use caskade_plugin_host::{HostOptions, Limits, Manifest, PluginHost, PluginServices};
use caskade_plugin_ui::Context;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugins/examples")
        .canonicalize()
        .unwrap()
}

fn built_ecosystem() -> &'static Path {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT.get_or_init(|| {
        let status = Command::new("node")
            .arg(examples().join("build.mjs"))
            .args([
                "retro-deploy",
                "local-mcp",
                "discord-rpc",
                "manuals-magazines",
                "gaming-journeys",
                "compare-games",
            ])
            .env(
                "CARGO_TARGET_DIR",
                Path::new(env!("CARGO_TARGET_TMPDIR")).join("plugin-guest"),
            )
            .env_remove("RUSTFLAGS")
            .env_remove("CARGO_ENCODED_RUSTFLAGS")
            .status()
            .expect("run node plugins/examples/build.mjs");
        assert!(status.success(), "building ecosystem plugins failed");
        examples()
    })
}

async fn setup() -> (
    tempfile::TempDir,
    LibraryStore,
    SettingsService,
    Bus,
    PluginHost,
) {
    let temp = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(temp.path().join("plugins")).unwrap();
    let store = LibraryStore::in_memory().await.unwrap();
    let settings = SettingsService::new(store.clone());
    let bus = Bus::default();
    let host = PluginHost::new(
        PluginServices {
            store: store.clone(),
            bus: Some(bus.clone()),
            settings: Some(settings.clone()),
        },
        HostOptions {
            folders: vec![temp.path().join("plugins")],
            data: temp.path().join("plugin-data"),
            limits: Limits::default(),
        },
    )
    .unwrap();
    host.discover().await.unwrap();
    (temp, store, settings, bus, host)
}

async fn install(host: &PluginHost, folder: &Path) -> String {
    let manifest = Manifest::read(folder).unwrap();
    let preview = host.preview_folder(folder).await.unwrap();
    assert!(
        preview.plugin.errors.is_empty(),
        "manifest errors for {}: {:?}",
        manifest.id,
        preview.plugin.errors
    );
    let installed = host.install_folder(folder).await.unwrap();
    installed.id
}

#[tokio::test(flavor = "multi_thread")]
async fn ecosystem_plugins_install_and_operate_offline() {
    let root = built_ecosystem();
    let (_temp, store, _settings, _bus, host) = setup().await;

    let mut g1 = Game::new("Super Metroid");
    g1.id = "g-sm".into();
    g1.platforms = vec!["Super Nintendo".into()];
    g1.genres = vec!["Adventure".into()];
    g1.release_date = Some("1994-03-19".into());
    store.upsert_game(&g1).await.unwrap();

    let mut g2 = Game::new("Sonic the Hedgehog");
    g2.id = "g-sonic".into();
    g2.platforms = vec!["Sega Genesis".into()];
    g2.genres = vec!["Platform".into()];
    g2.release_date = Some("1991-06-23".into());
    store.upsert_game(&g2).await.unwrap();

    // 1. #227 retro-deploy: folder mapping, format check, staging
    let deploy_id = install(&host, &root.join("retro-deploy")).await;
    let map_res: Value = serde_json::from_str(
        &host
            .request(
                &deploy_id,
                "resolveMapping",
                &json!({"target": "batocera", "platform": "Sega Genesis", "extension": ".md"})
                    .to_string(),
            )
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(map_res["folder"], "roms/megadrive");
    assert_eq!(map_res["compatible"], true);
    let stage = host
        .ui_act(
            &deploy_id,
            "game.actions",
            "deploy-game",
            "run",
            &Value::Null,
            &Context {
                game_id: Some("g-sonic".into()),
                ..Context::default()
            },
        )
        .await
        .unwrap();
    assert!(stage.notice.unwrap().contains("Sonic the Hedgehog"));
    let deploy_tree = host
        .ui_render(&deploy_id, "views", "deploy", &Context::default())
        .await
        .unwrap();
    assert!(
        serde_json::to_string(&deploy_tree)
            .unwrap()
            .contains("roms/megadrive")
    );

    // 2. #228 local-mcp: view renders tool directory
    let mcp_id = install(&host, &root.join("local-mcp")).await;
    let mcp_tree = host
        .ui_render(&mcp_id, "views", "mcp", &Context::default())
        .await
        .unwrap();
    assert!(
        serde_json::to_string(&mcp_tree)
            .unwrap()
            .contains("save_user_theme")
    );

    // 3. #229 discord-rpc: off by default and renders cleanly
    let discord_id = install(&host, &root.join("discord-rpc")).await;
    let discord_tree = host
        .ui_render(&discord_id, "views", "discord", &Context::default())
        .await
        .unwrap();
    assert!(
        serde_json::to_string(&discord_tree)
            .unwrap()
            .contains("Off by default")
    );

    // 4. #230 manuals-magazines: attach manual, bookmark page, link magazine
    let manuals_id = install(&host, &root.join("manuals-magazines")).await;
    host.request(
        &manuals_id,
        "attachManual",
        &json!({
            "id": "m-1",
            "gameId": "g-sm",
            "title": "Super Metroid Instruction Booklet",
            "fileName": "super-metroid.pdf",
            "pageCount": 42,
            "lastPage": 1
        })
        .to_string(),
    )
    .await
    .unwrap();
    host.request(
        &manuals_id,
        "bookmarkPage",
        &json!({"id": "m-1", "page": 17}).to_string(),
    )
    .await
    .unwrap();
    host.request(
        &manuals_id,
        "linkMagazinePage",
        &json!({
            "issueTitle": "Nintendo Power #60",
            "page": 24,
            "gameId": "g-sm",
            "gameTitle": "Super Metroid",
            "note": "Zebes map walkthrough"
        })
        .to_string(),
    )
    .await
    .unwrap();
    let tab_tree = host
        .ui_render(
            &manuals_id,
            "game.details.tabs",
            "manuals",
            &Context {
                game_id: Some("g-sm".into()),
                ..Context::default()
            },
        )
        .await
        .unwrap();
    let tab_json = serde_json::to_string(&tab_tree).unwrap();
    assert!(tab_json.contains("Page 17 of 42"));
    assert!(tab_json.contains("Nintendo Power #60"));

    // 5. #231 gaming-journeys: add game, export portable, import & match
    let journeys_id = install(&host, &root.join("gaming-journeys")).await;
    host.ui_act(
        &journeys_id,
        "game.actions",
        "add-to-journey",
        "run",
        &Value::Null,
        &Context {
            game_id: Some("g-sm".into()),
            ..Context::default()
        },
    )
    .await
    .unwrap();
    let exported = host
        .request(
            &journeys_id,
            "exportJourney",
            &json!({"id": "default"}).to_string(),
        )
        .await
        .unwrap();
    let imported: Value = serde_json::from_str(
        &host
            .request(
                &journeys_id,
                "importJourney",
                &json!({
                    "version": 1,
                    "journey": {
                        "id": "metroidvanias",
                        "name": "Metroidvania Roots",
                        "description": "Classics",
                        "steps": [
                            { "title": "Super Metroid", "note": "The template" },
                            { "title": "Castlevania: Symphony of the Night", "note": "Unowned test" }
                        ]
                    }
                })
                .to_string(),
            )
            .await
            .unwrap(),
    )
    .unwrap();
    assert!(exported.contains("Super Metroid"));
    assert_eq!(imported["steps"][0]["gameId"], "g-sm");
    assert!(imported["steps"][1]["gameId"].is_null());

    // 6. #232 compare-games: bulk selection bounds + side-by-side table
    let compare_id = install(&host, &root.join("compare-games")).await;
    let too_few = host
        .ui_act(
            &compare_id,
            "library.selection.actions",
            "compare",
            "run",
            &Value::Null,
            &Context {
                game_ids: vec!["g-sm".into()],
                ..Context::default()
            },
        )
        .await
        .unwrap();
    assert!(too_few.notice.unwrap().contains("2 and 6"));

    let loaded = host
        .ui_act(
            &compare_id,
            "library.selection.actions",
            "compare",
            "run",
            &Value::Null,
            &Context {
                game_ids: vec!["g-sm".into(), "g-sonic".into()],
                ..Context::default()
            },
        )
        .await
        .unwrap();
    assert!(loaded.notice.unwrap().contains("2 games"));
    let cmp_tree = host
        .ui_render(&compare_id, "views", "compare", &Context::default())
        .await
        .unwrap();
    let cmp_json = serde_json::to_string(&cmp_tree).unwrap();
    assert!(cmp_json.contains("Super Metroid") && cmp_json.contains("Sonic the Hedgehog"));
}
