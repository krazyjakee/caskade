//! The release feed and its signatures, served here (no network): a newer
//! release is found for this bundle, its download verifies, and a bundle
//! signed by another key, for another version or for none, is refused.
use super::*;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

struct Signer {
    key: minisign::KeyPair,
}

impl Signer {
    fn new() -> Self {
        Self {
            key: minisign::KeyPair::generate_unencrypted_keypair().unwrap(),
        }
    }

    /// The public key in the bundled format: base64 of minisign's.
    fn public_key(&self) -> String {
        base64::engine::general_purpose::STANDARD.encode(self.key.pk.to_box().unwrap().to_string())
    }

    /// `bytes`' signature in the release feed's format, for `version`.
    fn sign(&self, bytes: &[u8], version: &str) -> String {
        self.sign_with_comment(
            bytes,
            &format!("timestamp:1\tfile:caskade.AppImage\tversion:{version}"),
        )
    }

    /// `bytes`' signature with `comment` as its trusted comment.
    fn sign_with_comment(&self, bytes: &[u8], comment: &str) -> String {
        let signature =
            minisign::sign(Some(&self.key.pk), &self.key.sk, bytes, Some(comment), None).unwrap();
        base64::engine::general_purpose::STANDARD.encode(signature.to_string())
    }
}

const BUNDLE: &[u8] = b"\x7fELF a new AppImage";

async fn feed(server: &MockServer, version: &str, signature: &str) -> String {
    let url = format!("{}/caskade.AppImage", server.uri());
    let platforms = serde_json::json!({
        "linux-x86_64": {"signature": signature, "url": url},
        "linux-x86_64-appimage": {"signature": signature, "url": url},
        "linux-x86_64-deb": {"signature": signature, "url": url},
        "windows-x86_64": {"signature": signature, "url": url},
        "darwin-aarch64": {"signature": signature, "url": url},
        "darwin-x86_64": {"signature": signature, "url": url},
    });
    Mock::given(method("GET"))
        .and(path("/latest.json"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "version": version,
            "notes": "Better",
            "pub_date": "2026-11-10T00:00:00Z",
            "platforms": platforms,
        })))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/caskade.AppImage"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(BUNDLE))
        .mount(server)
        .await;
    format!("{}/latest.json", server.uri())
}

fn bundle() -> Bundle {
    if cfg!(windows) {
        Bundle::Nsis
    } else if cfg!(target_os = "macos") {
        Bundle::App
    } else {
        Bundle::AppImage
    }
}

#[test]
fn a_newer_signed_release_is_found_and_its_download_verifies() {
    crate::runtime::block_on(async {
        let server = MockServer::start().await;
        let signer = Signer::new();
        let endpoint = feed(&server, "0.2.0", &signer.sign(BUNDLE, "0.2.0")).await;
        let release = find(&endpoint, "0.1.4", bundle()).await.unwrap().unwrap();
        assert_eq!(release.version, "0.2.0");
        assert_eq!(release.notes.as_deref(), Some("Better"));
        let mut seen = 0;
        let bytes = download(
            &release,
            &signer.public_key(),
            Duration::from_secs(10),
            |got, _| seen = got,
        )
        .await
        .unwrap();
        assert_eq!(bytes, BUNDLE);
        assert_eq!(seen, BUNDLE.len() as u64);
        // Not newer: nothing to install.
        assert_eq!(find(&endpoint, "0.2.0", bundle()).await.unwrap(), None);
        assert_eq!(find(&endpoint, "v0.3.0", bundle()).await.unwrap(), None);
    });
}

#[test]
fn another_keys_or_another_versions_signature_is_refused() {
    crate::runtime::block_on(async {
        let server = MockServer::start().await;
        let (signer, stranger) = (Signer::new(), Signer::new());
        let endpoint = feed(&server, "0.2.0", &stranger.sign(BUNDLE, "0.2.0")).await;
        let release = find(&endpoint, "0.1.4", bundle()).await.unwrap().unwrap();
        let error = download(
            &release,
            &signer.public_key(),
            Duration::from_secs(10),
            |_, _| {},
        )
        .await
        .unwrap_err();
        assert!(error.contains("signature"), "{error}");
        // A genuine signature for an older version, replayed.
        let replayed = signer.sign(BUNDLE, "0.1.0");
        let error = verify(BUNDLE, &replayed, &signer.public_key(), "0.2.0").unwrap_err();
        assert!(error.contains("0.1.0"), "{error}");
        // A genuine signature that names no version could be any release's.
        let unversioned = signer.sign_with_comment(BUNDLE, "timestamp:1\tfile:caskade.AppImage");
        let error = verify(BUNDLE, &unversioned, &signer.public_key(), "0.2.0").unwrap_err();
        assert!(error.contains("no version"), "{error}");
        // A `v` before either version is the same version.
        assert!(
            verify(
                BUNDLE,
                &signer.sign(BUNDLE, "v0.2.0"),
                &signer.public_key(),
                "0.2.0"
            )
            .is_ok()
        );
        // And the bytes must be the signed ones.
        let error = verify(
            b"other bytes",
            &signer.sign(BUNDLE, "0.2.0"),
            &signer.public_key(),
            "0.2.0",
        )
        .unwrap_err();
        assert!(error.contains("signature"), "{error}");
    });
}

#[test]
fn the_shipped_key_is_readable() {
    let key = public_key().expect("the updater key in caskade-app/updater.pub");
    assert!(minisign_verify::PublicKey::decode(&base64_text(&key).unwrap()).is_ok());
}

#[test]
fn a_deb_takes_only_its_own_entry() {
    assert_eq!(Bundle::Deb.platforms().len(), 1);
    assert!(Bundle::Deb.platforms()[0].ends_with("-deb"));
    assert_eq!(Bundle::AppImage.platforms().len(), 2);
}

#[test]
fn only_caskades_own_appimage_counts() {
    let env = |appdir: &'static str| {
        move |name: &str| match name {
            "APPIMAGE" => Some(OsString::from("/home/p/Launcher.AppImage")),
            "APPDIR" => Some(OsString::from(appdir)),
            _ => None,
        }
    };
    // A deb started from another AppImage inherits its variables.
    let deb = Path::new("/usr/bin/caskade");
    assert_eq!(appimage(deb, env("/tmp/.mount_LauncherAbc")), None);
    let mounted = Path::new("/tmp/.mount_CaskadXyz/usr/bin/caskade");
    assert_eq!(
        appimage(mounted, env("/tmp/.mount_CaskadXyz")),
        Some(PathBuf::from("/home/p/Launcher.AppImage"))
    );
    if cfg!(target_os = "linux") {
        assert_eq!(
            Bundle::of(deb, env("/tmp/.mount_LauncherAbc")),
            Some(Bundle::Deb)
        );
        assert_eq!(
            Bundle::of(mounted, env("/tmp/.mount_CaskadXyz")),
            Some(Bundle::AppImage)
        );
    }
}

#[cfg(unix)]
#[test]
fn an_appimage_is_replaced_in_place_and_keeps_running_mode() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let appimage = temp.path().join("Caskade.AppImage");
    std::fs::write(&appimage, b"\x7fELF the old one").unwrap();
    std::fs::set_permissions(&appimage, std::fs::Permissions::from_mode(0o750)).unwrap();
    let sentinel = appimage.with_extension("update-partial");
    std::fs::write(&sentinel, b"mine").unwrap();
    replace_appimage(&appimage, BUNDLE).unwrap();
    assert_eq!(std::fs::read(&sentinel).unwrap(), b"mine");
    assert_eq!(std::fs::read(&appimage).unwrap(), BUNDLE);
    let mode = std::fs::metadata(&appimage).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o751);
    // Not an AppImage: the old one stays.
    assert!(replace_appimage(&appimage, b"<html>").is_err());
    assert_eq!(std::fs::read(&appimage).unwrap(), BUNDLE);
}

#[test]
fn a_failed_appimage_swap_removes_the_staged_download() {
    let temp = tempfile::tempdir().unwrap();
    let target = temp.path().join("Caskade.AppImage");
    // A directory forces the final rename to fail, even as root.
    std::fs::create_dir(&target).unwrap();
    assert!(replace_appimage(&target, BUNDLE).is_err());
    assert!(target.is_dir());
    assert_eq!(std::fs::read_dir(temp.path()).unwrap().count(), 1);
}

#[test]
fn only_installer_files_are_cleaned() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("app-updates/nsis-fixture");
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["caskade-setup.exe", "sentinel"] {
        std::fs::write(dir.join(name), b"test").unwrap();
    }
    cleanup_installers(temp.path());
    assert!(dir.join("sentinel").exists());
    assert!(!dir.join("caskade-setup.exe").exists());
}

#[test]
fn installer_staging_survives_only_a_successful_handoff() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("app-updates");
    let install = |ok: bool| {
        stage_installer(temp.path(), b"MZ fixture", |exe| {
            assert_eq!(std::fs::read(exe)?, b"MZ fixture");
            if ok {
                Ok(())
            } else {
                Err(std::io::Error::other("installer launch failed"))
            }
        })
    };
    assert!(install(false).is_err());
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
    install(true).unwrap();
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
    cleanup_installers(temp.path());
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
}

#[test]
fn an_interrupted_app_unpack_keeps_the_original_and_allows_retry() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("Caskade.app");
    std::fs::create_dir(&app).unwrap();
    std::fs::write(app.join("version"), b"old").unwrap();
    let unpack = |dir: &Path| {
        let bundle = dir.join("Caskade.app");
        std::fs::create_dir(&bundle)?;
        std::fs::write(bundle.join("version"), b"new")
    };
    let result = swap_app(&app, |dir| {
        unpack(dir)?;
        Err(std::io::Error::other("incomplete archive"))
    });
    assert!(result.is_err());
    assert_eq!(std::fs::read(app.join("version")).unwrap(), b"old");
    assert_eq!(std::fs::read_dir(temp.path()).unwrap().count(), 1);
    swap_app(&app, unpack).unwrap();
    assert_eq!(std::fs::read(app.join("version")).unwrap(), b"new");
    assert_eq!(std::fs::read_dir(temp.path()).unwrap().count(), 1);
}
