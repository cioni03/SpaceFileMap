use serde::Deserialize;
#[cfg(any(all(target_os = "linux", target_arch = "x86_64"), test))]
use sha2::{Digest, Sha256};
#[cfg(any(all(target_os = "linux", target_arch = "x86_64"), test))]
use std::io::Read;
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::Duration,
};

#[cfg(any(all(target_os = "linux", target_arch = "x86_64"), all(unix, test)))]
mod install;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub use install::{Prepared, Target};

// CI embeds the public distribution repository (also usable for a staging fork).
const REPOSITORY: &str = match option_env!("SPACEFILEMAP_UPDATE_REPOSITORY") {
    Some(repo) => repo,
    None => "cioni03/SpaceFileMap",
};
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX_ASSET: u64 = 256 * 1024 * 1024;
type Version = [u16; 3];

fn version(s: &str) -> Option<Version> {
    let mut parts = s.split('.');
    let mut numbers = [0; 3];
    for n in &mut numbers {
        let part = parts.next()?;
        if part.is_empty()
            || !part.bytes().all(|b| b.is_ascii_digit())
            || (part.len() > 1 && part.starts_with('0'))
        {
            return None;
        }
        *n = part.parse().ok()?;
    }
    parts.next().is_none().then_some(numbers)
}

fn tag_version(tag: &str) -> Option<Version> {
    // Releases predating this workflow may have an unprefixed tag.
    version(tag.strip_prefix('v').unwrap_or(tag))
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Clone, Deserialize)]
struct Asset {
    name: String,
    state: String,
    browser_download_url: String,
    size: u64,
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    digest: Option<String>,
}

#[derive(Clone)]
pub struct Update {
    pub tag: String,
    pub release_url: String,
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    asset: Asset,
}

fn asset_suffix(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("macos", "x86_64" | "aarch64") => Some("macOS.dmg"),
        ("windows", "x86_64") => Some("Windows.exe"),
        ("linux", "x86_64") => Some("Linux.AppImage"),
        _ => None,
    }
}

fn select(
    release: Release,
    installed: Version,
    skipped: Option<&str>,
    os: &str,
    arch: &str,
) -> Option<Update> {
    let tag = release.tag_name;
    let candidate = tag_version(&tag)?;
    if release.draft
        || release.prerelease
        || candidate <= installed
        || skipped
            .and_then(tag_version)
            .is_some_and(|v| candidate <= v)
    {
        return None;
    }
    let suffix = asset_suffix(os, arch)?;
    let release_url = format!("https://github.com/{REPOSITORY}/releases/tag/{tag}");
    // Stable names support GitHub's /releases/latest/download links.
    let name = format!("SpaceFileMap-{suffix}");
    let legacy_name = format!("SpaceFileMap-{}-{suffix}", tag.trim_start_matches('v'));
    let download_base = format!("https://github.com/{REPOSITORY}/releases/download/{tag}");
    let _asset = release.assets.into_iter().find(|asset| {
        (asset.name == name || asset.name == legacy_name)
            && asset.state == "uploaded"
            && asset.browser_download_url == format!("{download_base}/{}", asset.name)
            && (1..=MAX_ASSET).contains(&asset.size)
    })?;
    Some(Update {
        tag,
        release_url,
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        asset: _asset,
    })
}

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .timeout_global(Some(timeout))
        .user_agent(format!("SpaceFileMap/{APP_VERSION}"))
        .build()
        .into()
}

pub fn check() -> Option<Update> {
    let installed = version(APP_VERSION)?;
    let skipped = preferences().and_then(|p| load_skip(&p));
    let release = agent(Duration::from_secs(8))
        .get(format!(
            "https://api.github.com/repos/{REPOSITORY}/releases/latest"
        ))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .call()
        .ok()?
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_json()
        .ok()?;
    select(
        release,
        installed,
        skipped.as_deref(),
        env::consts::OS,
        env::consts::ARCH,
    )
}

fn preferences() -> Option<PathBuf> {
    let base = match env::consts::OS {
        "windows" => PathBuf::from(env::var_os("LOCALAPPDATA")?),
        "macos" => PathBuf::from(env::var_os("HOME")?).join("Library/Application Support"),
        _ => env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?,
    };
    base.is_absolute()
        .then(|| base.join("SpaceFileMap").join("skipped-update"))
}

fn load_skip(path: &Path) -> Option<String> {
    let tag = fs::read_to_string(path).ok()?;
    tag_version(tag.trim()).map(|_| tag.trim().to_owned())
}

fn save_skip(path: &Path, tag: &str) -> io::Result<()> {
    let dir = path.parent().ok_or(io::ErrorKind::NotFound)?;
    fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    writeln!(file, "{tag}")?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

impl Update {
    pub fn skip(&self) -> io::Result<()> {
        save_skip(&preferences().ok_or(io::ErrorKind::NotFound)?, &self.tag)
    }
}

#[cfg(any(all(target_os = "linux", target_arch = "x86_64"), test))]
fn parse_digest(value: &str) -> Option<[u8; 32]> {
    let hex = value.strip_prefix("sha256:")?;
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut digest = [0; 32];
    for (i, byte) in digest.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(digest)
}

#[cfg(any(all(target_os = "linux", target_arch = "x86_64"), test))]
fn verify_download(
    mut source: impl Read,
    mut dest: impl Write,
    size: u64,
    expected: [u8; 32],
) -> io::Result<()> {
    let mut hash = Sha256::new();
    let mut left = size;
    let mut buf = [0; 32768];
    loop {
        let n = source.read(&mut buf)?;
        if n == 0 {
            break;
        }
        left = left
            .checked_sub(n as u64)
            .ok_or(io::ErrorKind::InvalidData)?;
        hash.update(&buf[..n]);
        dest.write_all(&buf[..n])?;
    }
    let actual: [u8; 32] = hash.finalize().into();
    if left != 0 || actual != expected {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Dimensione o SHA-256 non corrispondente",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, suffix: &str) -> Release {
        let name = format!("SpaceFileMap-{}-{suffix}", tag.trim_start_matches('v'));
        let url = format!("https://github.com/{REPOSITORY}/releases/download/{tag}/{name}");
        Release {
            tag_name: tag.into(),
            draft: false,
            prerelease: false,
            assets: vec![Asset {
                name,
                state: "uploaded".into(),
                browser_download_url: url,
                size: 100,
                #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
                digest: None,
            }],
        }
    }

    fn linux(release: Release, skipped: Option<&str>) -> Option<Update> {
        select(release, [1, 9, 0], skipped, "linux", "x86_64")
    }

    #[test]
    fn only_newer_stable_numeric_versions() {
        let make = |tag| release(tag, "Linux.AppImage");
        assert!(linux(make("v1.10.0"), None).is_some());
        assert!(linux(make("1.10.0"), None).is_some());
        for tag in [
            "v1.9.0",
            "v1.8.99",
            "v2.0.0-beta",
            "v02.0.0",
            "v2.0",
            "v+2.0.0",
        ] {
            assert!(linux(make(tag), None).is_none(), "{tag}");
        }
        let mut r = make("v2.0.0");
        r.draft = true;
        assert!(linux(r, None).is_none());
        let mut r = make("v2.0.0");
        r.prerelease = true;
        assert!(linux(r, None).is_none());
    }

    #[test]
    fn skipped_tag_survives_restarts_but_does_not_hide_next_release() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences/skipped");
        save_skip(&path, "v1.9.9").unwrap();
        save_skip(&path, "v1.10.0").unwrap();
        let saved = load_skip(&path);
        for tag in ["v1.10.0", "1.10.0", "v1.9.9"] {
            assert!(linux(release(tag, "Linux.AppImage"), saved.as_deref()).is_none());
        }
        assert!(linux(release("v1.11.0", "Linux.AppImage"), saved.as_deref()).is_some());
    }

    #[test]
    fn requires_the_expected_compatible_asset() {
        assert!(linux(release("v2.0.0", "Windows.exe"), None).is_none());
        let make = || release("v2.0.0", "Windows.exe");
        assert!(select(make(), [1, 0, 0], None, "windows", "aarch64").is_none());
        assert!(select(make(), [1, 0, 0], None, "windows", "x86_64").is_some());
        for arch in ["aarch64", "x86_64"] {
            assert!(select(
                release("v2.0.0", "macOS.dmg"),
                [1, 0, 0],
                None,
                "macos",
                arch
            )
            .is_some());
        }
        let mut r = release("v2.0.0", "Linux.AppImage");
        r.assets[0].browser_download_url = "https://example.org/file".into();
        assert!(linux(r, None).is_none());
    }

    #[test]
    fn accepts_stable_download_name_only_at_the_expected_tag_url() {
        let mut r = release("v2.0.0", "Linux.AppImage");
        r.assets[0].name = "SpaceFileMap-Linux.AppImage".into();
        assert!(linux(r, None).is_none());
        let mut r = release("v2.0.0", "Linux.AppImage");
        r.assets[0].name = "SpaceFileMap-Linux.AppImage".into();
        r.assets[0].browser_download_url = format!(
            "https://github.com/{REPOSITORY}/releases/download/v2.0.0/{}",
            r.assets[0].name
        );
        assert!(linux(r, None).is_some());
    }

    #[test]
    fn rejects_bad_hash_and_short_or_oversized_download() {
        let hash =
            parse_digest("sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
                .unwrap();
        assert!(parse_digest("sha256:xyz").is_none());
        let mut dest = Vec::new();
        verify_download(&b"abc"[..], &mut dest, 3, hash).unwrap();
        assert_eq!(dest, b"abc");
        for invalid in [b"abd".as_slice(), b"ab", b"abcd"] {
            assert!(verify_download(invalid, io::sink(), 3, hash).is_err());
        }
    }
}
