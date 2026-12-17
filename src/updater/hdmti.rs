//! Updates of the HDMTIDesk variants, from the releases of the HDMTI repository.
//!
//! Each release has, for each variant, a package, a manifest that describes it and the signature of
//! the manifest. Only packages signed with the HDMTI key are installed. The repository is public and
//! the Cliente installer carries the hash of the default password, so its package is encrypted with
//! a key only Cliente builds have.

use super::{
    artifact::fetch_update_sidecar_bytes, download::ensure_verified_update_artifact,
    has_no_active_conns, remove_update_file, update_new_version,
};
use crate::hdmti::Variant;
use hbb_common::{
    anyhow::anyhow,
    bail,
    base64::{engine::general_purpose::STANDARD, Engine as _},
    config::LocalConfig,
    get_time, log,
    sodiumoxide::crypto::{
        sign::{verify_detached, PublicKey, Signature},
        stream::chacha20,
    },
    ResultType,
};
use serde_derive::Deserialize;
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

const RELEASES_URL: &str = "https://github.com/matheushdmti/rustdesk/releases";
const SIGNATURE_CONTEXT: &[u8] = b"HDMTIDesk update v1\n";
const MAX_PACKAGE_SIZE: u64 = 300 * 1024 * 1024;

/// The service installs a new version within a day. After this long something is stopping it, and
/// the person is told.
const OVERDUE_MS: i64 = 48 * 60 * 60 * 1000;
const OPTION_UPDATE_SEEN: &str = "hdmti-update-seen";

#[derive(Debug, Deserialize)]
struct Manifest {
    variant: String,
    version: String,
    /// Number of the build that made it. A lower or equal one is never installed.
    build: u64,
    tag: String,
    file: String,
    package_size: u64,
    package_sha256: String,
    exe_size: u64,
    exe_sha256: String,
    /// Empty when the package is the installer itself, not encrypted.
    nonce: String,
}

fn variant_name(variant: Variant) -> &'static str {
    match variant {
        Variant::Cliente => "cliente",
        Variant::Suporte => "suporte",
    }
}

fn current_build() -> u64 {
    option_env!("HDMTI_BUILD")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
}

fn is_plain_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

fn verify_manifest(
    bytes: &[u8],
    signature: &[u8],
    public_key: &str,
    variant: Variant,
) -> ResultType<Manifest> {
    let public_key = STANDARD
        .decode(public_key)
        .ok()
        .and_then(|k| PublicKey::from_slice(&k))
        .ok_or_else(|| anyhow!("invalid update public key"))?;
    let signature = STANDARD
        .decode(String::from_utf8_lossy(signature).trim())
        .ok()
        .and_then(|s| Signature::from_bytes(&s).ok())
        .ok_or_else(|| anyhow!("invalid update signature"))?;
    if !verify_detached(
        &signature,
        &[SIGNATURE_CONTEXT, bytes].concat(),
        &public_key,
    ) {
        bail!("update manifest is not signed by HDMTI");
    }
    let manifest: Manifest = serde_json::from_slice(bytes)?;
    if manifest.variant != variant_name(variant) {
        bail!("update manifest is for another program");
    }
    if !is_plain_name(&manifest.tag) || !is_plain_name(&manifest.file) {
        bail!("invalid name in the update manifest");
    }
    if manifest.package_size > MAX_PACKAGE_SIZE || manifest.exe_size > MAX_PACKAGE_SIZE {
        bail!("update package is too large");
    }
    if variant == Variant::Cliente && manifest.nonce.is_empty() {
        bail!("update package is not encrypted");
    }
    Ok(manifest)
}

fn decrypt(package: &mut [u8], nonce: &str, key: &str) -> ResultType<()> {
    let nonce = STANDARD
        .decode(nonce)
        .ok()
        .and_then(|n| chacha20::Nonce::from_slice(&n))
        .ok_or_else(|| anyhow!("invalid update nonce"))?;
    let key = STANDARD
        .decode(key)
        .ok()
        .and_then(|k| chacha20::Key::from_slice(&k))
        .ok_or_else(|| anyhow!("invalid update key"))?;
    chacha20::stream_xor_inplace(package, &nonce, &key);
    Ok(())
}

/// The published version, when it is newer than this one.
fn newer_version() -> ResultType<Option<Manifest>> {
    let Some(variant) = crate::hdmti::variant() else {
        return Ok(None);
    };
    let public_key = option_env!("HDMTI_UPDATE_PUBLIC_KEY").unwrap_or_default();
    if public_key.is_empty() || current_build() == 0 {
        log::info!("This build does not update itself");
        return Ok(None);
    }
    let url = format!(
        "{RELEASES_URL}/latest/download/hdmti-update-{}.json",
        variant_name(variant)
    );
    let bytes = fetch_update_sidecar_bytes(&url)?;
    let signature = fetch_update_sidecar_bytes(&format!("{url}.sig"))?;
    let manifest = verify_manifest(&bytes, &signature, public_key, variant)?;
    Ok((manifest.build > current_build()).then_some(manifest))
}

/// Downloads the installer. What runs it checks its hash again, on a copy nobody else can change.
fn download(manifest: &Manifest) -> ResultType<PathBuf> {
    let url = format!("{RELEASES_URL}/download/{}/{}", manifest.tag, manifest.file);
    let id = hbb_common::rand::random::<u64>();
    let exe = std::env::temp_dir().join(format!("hdmtidesk-{id}.exe"));
    if manifest.nonce.is_empty() {
        ensure_verified_update_artifact(
            &url,
            &exe,
            manifest.package_size,
            &manifest.package_sha256,
        )?;
        return Ok(exe);
    }
    let package = std::env::temp_dir().join(format!("hdmtidesk-{id}.package"));
    ensure_verified_update_artifact(
        &url,
        &package,
        manifest.package_size,
        &manifest.package_sha256,
    )?;
    let bytes = std::fs::read(&package);
    remove_update_file(&package);
    let mut bytes = bytes?;
    decrypt(
        &mut bytes,
        &manifest.nonce,
        option_env!("HDMTI_UPDATE_KEY").unwrap_or_default(),
    )?;
    if let Err(err) = write_new_file(&exe, &bytes) {
        remove_update_file(&exe);
        return Err(err);
    }
    Ok(exe)
}

fn write_new_file(path: &Path, bytes: &[u8]) -> ResultType<()> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(bytes)?;
    Ok(())
}

/// Called by the service, which does not need an administrator to install.
pub(super) fn check_update() -> ResultType<()> {
    let Some(manifest) = newer_version()? else {
        return Ok(());
    };
    if !has_no_active_conns() {
        bail!("Build {} waits for the session to end", manifest.build);
    }
    let exe = download(&manifest)?;
    if !has_no_active_conns() {
        remove_update_file(&exe);
        bail!("Build {} waits for the session to end", manifest.build);
    }
    log::info!("Updating to build {}", manifest.build);
    update_new_version(false, &manifest.version, &exe, &manifest.exe_sha256);
    remove_update_file(&exe);
    Ok(())
}

/// Whether there is a new version the service will not install by itself.
pub fn is_pending() -> ResultType<bool> {
    let Some(manifest) = newer_version()? else {
        return Ok(false);
    };
    if !crate::platform::is_installed() || !crate::platform::is_self_service_running() {
        return Ok(true);
    }
    let now = get_time();
    let seen = LocalConfig::get_option(OPTION_UPDATE_SEEN);
    match seen_at(&seen, manifest.build) {
        Some(at) => Ok(now - at > OVERDUE_MS),
        None => {
            LocalConfig::set_option(
                OPTION_UPDATE_SEEN.to_owned(),
                format!("{}:{now}", manifest.build),
            );
            Ok(false)
        }
    }
}

/// When this build was first seen, from `<build>:<time>`.
fn seen_at(seen: &str, build: u64) -> Option<i64> {
    let (seen_build, at) = seen.split_once(':')?;
    (seen_build.parse() == Ok(build)).then(|| at.parse().ok())?
}

/// Called by the person. Windows asks for an administrator.
pub fn update_now() -> ResultType<()> {
    static RUNNING: AtomicBool = AtomicBool::new(false);
    if RUNNING.swap(true, Ordering::SeqCst) {
        bail!("The update is already running");
    }
    let result = update_now_();
    RUNNING.store(false, Ordering::SeqCst);
    result
}

fn update_now_() -> ResultType<()> {
    let Some(manifest) = newer_version()? else {
        return Ok(());
    };
    let exe = download(&manifest)?;
    if !crate::platform::is_installed() {
        crate::platform::copy_and_verify_update_file_sha256(
            exe.to_str().unwrap_or_default(),
            &manifest.exe_sha256,
        )?
        .cleanup();
        std::process::Command::new(&exe).arg("--install").spawn()?;
        return Ok(());
    }
    let result = crate::platform::update_to_verified(
        exe.to_str().unwrap_or_default(),
        &manifest.exe_sha256,
        manifest.exe_size,
    );
    remove_update_file(&exe);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    // Made by res/hdmti-update.py with throwaway keys.
    const PUBLIC_KEY: &str = "RxdSBewuigjx+V0MuZf7jb45LLfHSX+tpIZcZE+pxCw=";
    const KEY: &str = "qbqTyLJELvshJufYBaTQuqxa3JKjXD36l28pP2JsQ4Y=";
    const MANIFEST: &[u8] = br#"{"variant": "cliente", "version": "1.5.5", "build": 8, "tag": "hdmti-v1.5.5-8", "file": "hdmti-update-cliente.package", "package_size": 200, "package_sha256": "8bdb9afa448e498b1d24b121aa0234c79989eb939c0dcc2c61c7ca8da51cd359", "exe_size": 200, "exe_sha256": "7a50ffead2cf9c9fffdb8a110f1302bbf844ebfa7fb3e7e176eefa40d089bc59", "nonce": "ZkxFF/fSMws="}"#;
    const SIGNATURE: &[u8] =
        b"9tqh2ubLyjQE/ZKQ+83X2+nppjFWbDz/Q13XFubPvS2ZRzHCKh7ziRQcSTUoPI0cmQm0kwn8azUySK6LrqzQAg==";
    const PACKAGE: &str = "uRmXV62HdvTA/oidSr2pjj+0F2RP5mdb8fkUD4URIWHU+/xdvELOSDzyXGO+fMo399Ug46SxxAUnuWBw/NMedoH88yikuara2qcN1Ti4o/EYKzDT+eM8yqHUAQMJEajnikc8A40VATr0M4HOfxI46oggIqx1aA3ZxD+DZmQjxdKva7LtX+hWjA1clkdZXf41XsyupZKSTVmzj5r5E6L++8UPaIv0B7Z/f8v9vhxqXyw4a/cUDImaLvUfiYrLiJstNu7tnAZaWpA=";

    #[test]
    fn accepts_only_signed_manifests_of_the_same_variant() {
        let verify = |bytes: &[u8], variant| verify_manifest(bytes, SIGNATURE, PUBLIC_KEY, variant);
        assert_eq!(verify(MANIFEST, Variant::Cliente).unwrap().build, 8);
        assert!(verify(MANIFEST, Variant::Suporte).is_err());
        let changed = String::from_utf8_lossy(MANIFEST).replace("\"build\": 8", "\"build\": 9");
        assert_ne!(changed.as_bytes(), MANIFEST);
        assert!(verify(changed.as_bytes(), Variant::Cliente).is_err());
        assert!(verify_manifest(MANIFEST, b"", PUBLIC_KEY, Variant::Cliente).is_err());
        assert!(verify_manifest(MANIFEST, SIGNATURE, "", Variant::Cliente).is_err());
    }

    #[test]
    fn decrypts_the_package() {
        let manifest = verify_manifest(MANIFEST, SIGNATURE, PUBLIC_KEY, Variant::Cliente).unwrap();
        let mut package = STANDARD.decode(PACKAGE).unwrap();
        assert_eq!(package.len() as u64, manifest.package_size);
        decrypt(&mut package, &manifest.nonce, KEY).unwrap();
        // Longer than one cipher block.
        assert_eq!(package, b"HDMTIDesk ".repeat(20));
        assert!(decrypt(&mut package, &manifest.nonce, "").is_err());
    }

    #[test]
    fn names_stay_inside_the_release() {
        assert!(is_plain_name("hdmti-v1.5.5-8"));
        for name in ["", ".", "..", "../x", "a/b", "a\\b", "a b", "a?b", "a%2f"] {
            assert!(!is_plain_name(name), "{name}");
        }
    }

    #[test]
    fn remembers_when_a_build_was_seen() {
        assert_eq!(seen_at("8:1000", 8), Some(1000));
        assert_eq!(seen_at("7:1000", 8), None);
        assert_eq!(seen_at("", 8), None);
        assert_eq!(seen_at("8:x", 8), None);
    }
}
