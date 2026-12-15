//! Self-update from the GitHub releases published for the server.
//!
//! `dev` is the rolling prerelease built from `main`; `stable` is the latest
//! tagged release. Installing verifies the archive against `SHA256SUMS`,
//! extracts the server binary and replaces the running executable in place.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// GitHub repository that publishes the server releases.
pub const RELEASE_REPO: &str = "vasilvestre/OneArrt";
const MAX_DOWNLOAD_BYTES: u64 = 256 * 1024 * 1024;
const MAX_BINARY_BYTES: u64 = 512 * 1024 * 1024;
static INSTALLING: AtomicBool = AtomicBool::new(false);
/// Path of the freshly installed executable, captured before the running binary
/// is replaced so `/proc/self/exe` cannot point at the deleted old inode.
static RESTART_EXE: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Stable,
    Dev,
}

impl Channel {
    pub fn name(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Dev => "dev",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "" | "stable" | "release" | "latest" => Some(Self::Stable),
            "dev" | "nightly" | "prerelease" => Some(Self::Dev),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub enum UpdateError {
    Conflict(String),
    Unsupported(String),
    Upstream(String),
    Install(String),
}

impl std::fmt::Display for UpdateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Conflict(message)
            | Self::Unsupported(message)
            | Self::Upstream(message)
            | Self::Install(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for UpdateError {}

#[derive(Clone, Debug, Serialize)]
pub struct UpdateInfo {
    pub channel: String,
    pub current_version: String,
    pub current_commit: Option<String>,
    pub variant: String,
    pub target: Option<String>,
    pub supported: bool,
    pub install_supported: bool,
    pub available: bool,
    pub latest_tag: Option<String>,
    pub latest_commit: Option<String>,
    pub published_at: Option<String>,
    pub release_url: Option<String>,
    pub notes: Option<String>,
    pub asset: Option<String>,
    pub size: Option<u64>,
    pub message: Option<String>,
}

#[derive(Clone, Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    target_commitish: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    assets: Vec<ReleaseAsset>,
}

#[derive(Clone, Deserialize)]
struct ReleaseAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

/// Check the newest release for `channel` against this build.
pub async fn check(channel: Channel) -> Result<UpdateInfo, UpdateError> {
    check_with(channel, &api_base(), &repo()).await
}

/// Same as [`check`], against an explicit GitHub API base and repository. The
/// base is injectable so tests can point at a wiremock server.
pub async fn check_with(
    channel: Channel,
    api_base: &str,
    repo: &str,
) -> Result<UpdateInfo, UpdateError> {
    let client = http_client(20);
    let release = fetch_release(&client, channel, api_base, repo).await?;
    Ok(info_for(channel, release))
}

/// Download, verify and install the release for `channel`. The caller restarts
/// the process afterwards with [`schedule_restart`].
pub async fn install(channel: Channel) -> Result<UpdateInfo, UpdateError> {
    if !cfg!(unix) {
        return Err(UpdateError::Unsupported(
            "automatic update is not supported on this platform".into(),
        ));
    }
    if INSTALLING.swap(true, Ordering::SeqCst) {
        return Err(UpdateError::Conflict(
            "an update is already in progress".into(),
        ));
    }
    match install_inner(channel).await {
        Ok(info) => Ok(info),
        Err(error) => {
            INSTALLING.store(false, Ordering::SeqCst);
            Err(error)
        }
    }
}

async fn install_inner(channel: Channel) -> Result<UpdateInfo, UpdateError> {
    let client = http_client(20);
    let release = fetch_release(&client, channel, &api_base(), &repo()).await?;
    let mut info = info_for(channel, release.clone());
    if !info.supported {
        return Err(UpdateError::Unsupported(info.message.unwrap_or_else(
            || "this platform is not published as a release asset".into(),
        )));
    }
    let Some(release) = release else {
        return Err(UpdateError::Conflict(
            info.message
                .unwrap_or_else(|| "no release is published yet".into()),
        ));
    };
    if !info.available {
        return Err(UpdateError::Conflict(
            info.message.unwrap_or_else(|| "already up to date".into()),
        ));
    }
    let target = target_triple().ok_or_else(|| {
        UpdateError::Unsupported("this platform is not published as a release asset".into())
    })?;
    let asset_name = info.asset.clone().ok_or_else(|| {
        UpdateError::Conflict(format!(
            "release {} has no build for {target}",
            release.tag_name
        ))
    })?;
    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name == asset_name)
        .ok_or_else(|| UpdateError::Upstream("the release asset disappeared".into()))?;
    let sums = release
        .assets
        .iter()
        .find(|asset| asset.name == "SHA256SUMS")
        .ok_or_else(|| UpdateError::Upstream("the release has no SHA256SUMS".into()))?;

    let download = http_client(180);
    let archive = fetch_bytes(&download, &asset.browser_download_url, "update archive").await?;
    let sums_bytes = fetch_bytes(&download, &sums.browser_download_url, "checksum file").await?;
    let sums_text = String::from_utf8(sums_bytes)
        .map_err(|_| UpdateError::Upstream("SHA256SUMS is not UTF-8".into()))?;
    let expected = sha256_for(&sums_text, &asset.name).ok_or_else(|| {
        UpdateError::Upstream(format!("SHA256SUMS has no entry for {}", asset.name))
    })?;
    let actual = sha256_hex(&archive);
    if !actual.eq_ignore_ascii_case(&expected) {
        return Err(UpdateError::Upstream(format!(
            "checksum mismatch for {}",
            asset.name
        )));
    }
    let binary = extract_binary(&archive, &asset.name, binary_name())?;
    let exe = std::env::current_exe().map_err(|error| {
        UpdateError::Install(format!("cannot locate the running binary: {error}"))
    })?;
    install_binary(&binary, &exe)?;
    if let Ok(mut path) = RESTART_EXE.lock() {
        *path = Some(exe);
    }
    info.message = Some(format!(
        "Installed onerarrt {}; restarting now.",
        release.tag_name
    ));
    Ok(info)
}

fn http_client(timeout_secs: u64) -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent(concat!("onerarrt/", env!("CARGO_PKG_VERSION")))
        .build()
        .unwrap_or_default()
}

fn api_base() -> String {
    std::env::var("ONERARRT_UPDATE_API_URL")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "https://api.github.com".to_string())
}

fn repo() -> String {
    std::env::var("ONERARRT_UPDATE_REPO")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| RELEASE_REPO.to_string())
}

async fn fetch_release(
    client: &reqwest::Client,
    channel: Channel,
    api_base: &str,
    repo: &str,
) -> Result<Option<Release>, UpdateError> {
    let url = match channel {
        Channel::Stable => format!("{api_base}/repos/{repo}/releases/latest"),
        Channel::Dev => format!("{api_base}/repos/{repo}/releases/tags/dev"),
    };
    let response = client
        .get(&url)
        .send()
        .await
        .map_err(|error| UpdateError::Upstream(format!("GitHub request failed: {error}")))?;
    let status = response.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        let detail: String = body.trim().chars().take(200).collect();
        let suffix = if detail.is_empty() {
            String::new()
        } else {
            format!(": {detail}")
        };
        return Err(UpdateError::Upstream(format!(
            "GitHub answered {status}{suffix}"
        )));
    }
    response
        .json::<Release>()
        .await
        .map(Some)
        .map_err(|error| UpdateError::Upstream(format!("GitHub release JSON is invalid: {error}")))
}

async fn fetch_bytes(
    client: &reqwest::Client,
    url: &str,
    what: &str,
) -> Result<Vec<u8>, UpdateError> {
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|error| UpdateError::Upstream(format!("{what} download failed: {error}")))?;
    let status = response.status();
    if !status.is_success() {
        return Err(UpdateError::Upstream(format!(
            "{what} download answered {status}"
        )));
    }
    if response
        .content_length()
        .is_some_and(|length| length > MAX_DOWNLOAD_BYTES)
    {
        return Err(UpdateError::Upstream(format!("{what} is too large")));
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|error| UpdateError::Upstream(format!("{what} download failed: {error}")))?;
    if bytes.len() as u64 > MAX_DOWNLOAD_BYTES {
        return Err(UpdateError::Upstream(format!("{what} is too large")));
    }
    Ok(bytes.to_vec())
}

fn info_for(channel: Channel, release: Option<Release>) -> UpdateInfo {
    let target = target_triple();
    let variant = variant();
    let build_time = option_env!("ONERARRT_BUILD_TIME").and_then(|value| value.parse::<u64>().ok());
    let mut info = UpdateInfo {
        channel: channel.name().to_string(),
        current_version: env!("CARGO_PKG_VERSION").to_string(),
        current_commit: option_env!("ONERARRT_GIT_COMMIT")
            .filter(|commit| !commit.is_empty())
            .map(str::to_string),
        variant: variant.to_string(),
        target: target.map(str::to_string),
        supported: target.is_some(),
        install_supported: cfg!(unix) && target.is_some(),
        available: false,
        latest_tag: None,
        latest_commit: None,
        published_at: None,
        release_url: None,
        notes: None,
        asset: None,
        size: None,
        message: None,
    };
    let Some(release) = release else {
        info.message = Some(
            match channel {
                Channel::Stable => "No stable release has been published yet.",
                Channel::Dev => "No dev build has been published yet.",
            }
            .to_string(),
        );
        return info;
    };
    let tag = release.tag_name.clone();
    info.latest_tag = Some(tag.clone());
    info.latest_commit = release.target_commitish.clone();
    info.published_at = release.published_at.clone();
    info.release_url = release.html_url.clone();
    info.notes = release.body.clone();
    let Some(target) = target else {
        info.message = Some("This platform is not published as a release asset.".into());
        return info;
    };
    let Some(asset) = release
        .assets
        .iter()
        .find(|asset| asset.name == expected_asset(&tag, target, variant == "full"))
    else {
        info.message = Some(format!(
            "Release {tag} has no {variant} build for {target}."
        ));
        return info;
    };
    info.asset = Some(asset.name.clone());
    info.size = Some(asset.size);
    info.available = is_available(
        channel,
        &tag,
        info.current_commit.as_deref(),
        info.latest_commit.as_deref(),
        info.published_at.as_deref(),
        build_time,
    );
    if !info.available {
        info.message = Some(match channel {
            Channel::Stable => format!("onerarrt {} is up to date.", info.current_version),
            Channel::Dev
                if info
                    .current_commit
                    .as_deref()
                    .zip(info.latest_commit.as_deref())
                    .is_some_and(|(current, latest)| commit_matches(current, latest)) =>
            {
                "This dev build matches the published one.".to_string()
            }
            Channel::Dev => "This dev build is newer than the published one.".to_string(),
        });
    } else if !info.install_supported {
        info.message = Some(
            "A new release is available, but automatic install is not supported on this platform."
                .into(),
        );
    }
    info
}

fn is_available(
    channel: Channel,
    tag: &str,
    current_commit: Option<&str>,
    latest_commit: Option<&str>,
    published_at: Option<&str>,
    build_time: Option<u64>,
) -> bool {
    match channel {
        Channel::Stable => version_is_newer(tag.trim_start_matches('v'), env!("CARGO_PKG_VERSION")),
        Channel::Dev => {
            if current_commit
                .zip(latest_commit)
                .is_some_and(|(current, latest)| commit_matches(current, latest))
            {
                return false;
            }
            // A rolling dev release older than this binary would be a downgrade;
            // never offer it, even when its commit differs.
            let published = published_at.and_then(parse_timestamp);
            !matches!(
                (build_time, published, latest_commit),
                (Some(build), Some(published), Some(latest))
                    if !latest.trim().is_empty() && published <= build
            )
        }
    }
}

/// Parse a GitHub RFC 3339 UTC timestamp ("2026-12-13T20:02:53Z") as Unix seconds.
fn parse_timestamp(value: &str) -> Option<u64> {
    if value.len() < 19 || value.as_bytes().get(10) != Some(&b'T') {
        return None;
    }
    let year: i64 = value.get(0..4)?.parse().ok()?;
    let month: i64 = value.get(5..7)?.parse().ok()?;
    let day: i64 = value.get(8..10)?.parse().ok()?;
    let hour: u64 = value.get(11..13)?.parse().ok()?;
    let minute: u64 = value.get(14..16)?.parse().ok()?;
    let second: u64 = value.get(17..19)?.parse().ok()?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour >= 24
        || minute >= 60
        || second >= 61
    {
        return None;
    }
    let days = days_from_civil(year, month, day);
    if days < 0 {
        return None;
    }
    Some(days as u64 * 86_400 + hour * 3_600 + minute * 60 + second)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn commit_matches(first: &str, second: &str) -> bool {
    let first = first.trim();
    let second = second.trim();
    first.len() >= 7
        && second.len() >= 7
        && first
            .get(..7)
            .zip(second.get(..7))
            .is_some_and(|(first, second)| first.eq_ignore_ascii_case(second))
}

fn version_is_newer(candidate: &str, current: &str) -> bool {
    let candidate_numbers = version_numbers(candidate);
    let current_numbers = version_numbers(current);
    if candidate_numbers != current_numbers {
        return candidate_numbers > current_numbers;
    }
    !candidate.contains('-') && current.contains('-')
}

fn version_numbers(version: &str) -> Vec<u64> {
    let core = version
        .trim_start_matches('v')
        .split(['-', '+'])
        .next()
        .unwrap_or(version);
    let mut numbers: Vec<u64> = core
        .split('.')
        .filter_map(|part| part.parse().ok())
        .collect();
    numbers.resize(3, 0);
    numbers.truncate(3);
    numbers
}

pub fn target_triple() -> Option<&'static str> {
    if cfg!(all(
        target_os = "linux",
        target_arch = "x86_64",
        target_env = "gnu"
    )) {
        Some("x86_64-unknown-linux-gnu")
    } else if cfg!(all(
        target_os = "linux",
        target_arch = "x86_64",
        target_env = "musl"
    )) {
        Some("x86_64-unknown-linux-musl")
    } else if cfg!(all(
        target_os = "linux",
        target_arch = "aarch64",
        target_env = "gnu"
    )) {
        Some("aarch64-unknown-linux-gnu")
    } else if cfg!(all(
        target_os = "linux",
        target_arch = "aarch64",
        target_env = "musl"
    )) {
        Some("aarch64-unknown-linux-musl")
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Some("x86_64-apple-darwin")
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("aarch64-apple-darwin")
    } else if cfg!(all(
        target_os = "windows",
        target_arch = "x86_64",
        target_env = "msvc"
    )) {
        Some("x86_64-pc-windows-msvc")
    } else {
        None
    }
}

fn variant() -> &'static str {
    if cfg!(feature = "arr") {
        "full"
    } else {
        "media"
    }
}

fn binary_name() -> &'static str {
    if cfg!(windows) {
        "onerarrt.exe"
    } else {
        "onerarrt"
    }
}

fn expected_asset(tag: &str, target: &str, full: bool) -> String {
    let prefix = if full { "onerarrt-full" } else { "onerarrt" };
    let extension = if target.contains("windows") {
        "zip"
    } else {
        "tar.gz"
    };
    format!("{prefix}-{tag}-{target}.{extension}")
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn sha256_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let file = parts.next()?.trim_start_matches('*');
        (file == name && hash.len() == 64).then(|| hash.to_ascii_lowercase())
    })
}

fn extract_binary(
    archive: &[u8],
    asset_name: &str,
    binary_name: &str,
) -> Result<Vec<u8>, UpdateError> {
    if asset_name.ends_with(".zip") {
        extract_zip(archive, binary_name)
    } else {
        extract_tar_gz(archive, binary_name)
    }
}

fn extract_tar_gz(archive: &[u8], binary_name: &str) -> Result<Vec<u8>, UpdateError> {
    let decoder = flate2::read::GzDecoder::new(archive);
    let mut tar = tar::Archive::new(decoder);
    let entries = tar
        .entries()
        .map_err(|error| UpdateError::Upstream(format!("cannot read update archive: {error}")))?;
    for entry in entries {
        let entry = entry.map_err(|error| {
            UpdateError::Upstream(format!("cannot read update archive: {error}"))
        })?;
        let is_binary = entry
            .path()
            .ok()
            .and_then(|path| path.file_name().map(|name| name == binary_name))
            .unwrap_or(false);
        if !is_binary {
            continue;
        }
        let mut buffer = Vec::new();
        entry
            .take(MAX_BINARY_BYTES + 1)
            .read_to_end(&mut buffer)
            .map_err(|error| UpdateError::Upstream(format!("cannot unpack the update: {error}")))?;
        if buffer.len() as u64 > MAX_BINARY_BYTES {
            return Err(UpdateError::Upstream(
                "the server binary is too large".into(),
            ));
        }
        return Ok(buffer);
    }
    Err(UpdateError::Upstream(format!(
        "the archive has no {binary_name} binary"
    )))
}

fn extract_zip(archive: &[u8], binary_name: &str) -> Result<Vec<u8>, UpdateError> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(archive))
        .map_err(|error| UpdateError::Upstream(format!("cannot read update archive: {error}")))?;
    for index in 0..zip.len() {
        let file = zip.by_index(index).map_err(|error| {
            UpdateError::Upstream(format!("cannot read update archive: {error}"))
        })?;
        let name = file
            .name()
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .to_string();
        if name != binary_name {
            continue;
        }
        let mut buffer = Vec::new();
        file.take(MAX_BINARY_BYTES + 1)
            .read_to_end(&mut buffer)
            .map_err(|error| UpdateError::Upstream(format!("cannot unpack the update: {error}")))?;
        if buffer.len() as u64 > MAX_BINARY_BYTES {
            return Err(UpdateError::Upstream(
                "the server binary is too large".into(),
            ));
        }
        return Ok(buffer);
    }
    Err(UpdateError::Upstream(format!(
        "the archive has no {binary_name} binary"
    )))
}

fn install_binary(binary: &[u8], exe: &Path) -> Result<(), UpdateError> {
    let directory = exe
        .parent()
        .ok_or_else(|| UpdateError::Install("the running binary has no parent directory".into()))?;
    let file_name = exe
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| UpdateError::Install("the running binary has no file name".into()))?;
    let temp = directory.join(format!(".{file_name}.update-{}", std::process::id()));
    let write = || -> std::io::Result<()> {
        let mut file = std::fs::File::create(&temp)?;
        std::io::Write::write_all(&mut file, binary)?;
        file.sync_all()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(exe)
                .map(|metadata| metadata.permissions().mode())
                .unwrap_or(0o755);
            std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(mode))?;
        }
        let mut backup = exe.as_os_str().to_os_string();
        backup.push(".prev");
        std::fs::copy(exe, &backup)?;
        std::fs::rename(&temp, exe)?;
        Ok(())
    };
    write().map_err(|error| {
        let _ = std::fs::remove_file(&temp);
        UpdateError::Install(format!("cannot replace the running binary: {error}"))
    })
}

/// Replace this process with the newly installed binary after the response has
/// had time to reach the client.
pub fn schedule_restart() {
    #[cfg(unix)]
    {
        let exe = RESTART_EXE
            .lock()
            .ok()
            .and_then(|mut path| path.take())
            .or_else(|| {
                std::env::current_exe().ok().map(|path| {
                    let text = path.to_string_lossy();
                    let cleaned = text.strip_suffix(" (deleted)").unwrap_or(&text);
                    std::path::PathBuf::from(cleaned)
                })
            });
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(800)).await;
            let Some(exe) = exe else {
                tracing::error!("update installed but the executable path is unknown");
                return;
            };
            use std::os::unix::process::CommandExt;
            let mut command = std::process::Command::new(&exe);
            command.args(std::env::args_os().skip(1));
            let error = command.exec();
            tracing::error!(%error, "update installed but restarting failed");
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[test]
    fn compares_release_versions() {
        assert!(version_is_newer("0.2.0", "0.1.0"));
        assert!(version_is_newer("v0.10.0", "0.9.9"));
        assert!(!version_is_newer("0.1.0", "0.1.0"));
        assert!(!version_is_newer("0.1.0", "0.2.0"));
        assert!(version_is_newer("0.1.0", "0.1.0-dev.1"));
    }

    #[test]
    fn parses_github_timestamps() {
        assert_eq!(parse_timestamp("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_timestamp("2026-12-13T20:02:53Z"), Some(1_797_192_173));
        assert_eq!(parse_timestamp("not a timestamp"), None);
    }

    #[test]
    fn never_offers_an_older_dev_release() {
        let build = parse_timestamp("2026-12-15T10:00:00Z");
        let current = "e9f7cfd155d9bd9b93a03a20ebe5af97c1f2dad6";
        let latest = "407dc0a01b864976c80886a094d9ebf534e83057";
        assert!(!is_available(
            Channel::Dev,
            "dev",
            Some(current),
            Some(latest),
            Some("2026-12-13T20:02:53Z"),
            build,
        ));
        assert!(is_available(
            Channel::Dev,
            "dev",
            Some(current),
            Some(latest),
            Some("2026-12-15T11:00:00Z"),
            build,
        ));
        assert!(!is_available(
            Channel::Dev,
            "dev",
            Some(current),
            Some(current),
            Some("2026-12-15T11:00:00Z"),
            build,
        ));
    }

    #[test]
    fn parses_sha256sums_entries() {
        let sums = format!(
            "{}  onerarrt.tar.gz\n{} *onerarrt-full.tar.gz\n",
            "a".repeat(64),
            "B".repeat(64)
        );
        assert_eq!(sha256_for(&sums, "onerarrt.tar.gz"), Some("a".repeat(64)));
        assert_eq!(
            sha256_for(&sums, "onerarrt-full.tar.gz"),
            Some("b".repeat(64))
        );
        assert_eq!(sha256_for(&sums, "missing.tar.gz"), None);
    }

    #[test]
    fn extracts_the_server_binary_from_a_tar_gz_archive() {
        let payload = b"new server binary";
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        {
            let mut builder = tar::Builder::new(&mut encoder);
            let mut header = tar::Header::new_gnu();
            header.set_path("onerarrt-1/README.md").unwrap();
            header.set_size(5);
            header.set_mode(0o644);
            header.set_cksum();
            builder.append(&header, &b"hello"[..]).unwrap();
            let mut header = tar::Header::new_gnu();
            header.set_path("onerarrt-1/onerarrt").unwrap();
            header.set_size(payload.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            builder.append(&header, &payload[..]).unwrap();
            builder.finish().unwrap();
        }
        let archive = encoder.finish().unwrap();
        let extracted = extract_binary(
            &archive,
            "onerarrt-dev-x86_64-unknown-linux-musl.tar.gz",
            "onerarrt",
        )
        .unwrap();
        assert_eq!(extracted, payload);
    }

    #[test]
    fn install_binary_replaces_the_target_and_keeps_a_backup() {
        let directory = tempfile::tempdir().unwrap();
        let exe = directory.path().join("onerarrt");
        std::fs::write(&exe, b"old").unwrap();
        install_binary(b"new", &exe).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        let backup = directory.path().join("onerarrt.prev");
        assert_eq!(std::fs::read(backup).unwrap(), b"old");
    }

    #[tokio::test]
    async fn check_reports_a_newer_stable_release() {
        let server = MockServer::start().await;
        let target = target_triple().unwrap();
        let asset = expected_asset("v9.9.9", target, variant() == "full");
        Mock::given(method("GET"))
            .and(path("/repos/vasilvestre/OneArrt/releases/latest"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "tag_name": "v9.9.9",
                "published_at": "2026-12-15T00:00:00Z",
                "html_url": "https://github.com/vasilvestre/OneArrt/releases/tag/v9.9.9",
                "assets": [{
                    "name": asset,
                    "browser_download_url": format!("{}/asset.tar.gz", server.uri()),
                    "size": 123
                }]
            })))
            .mount(&server)
            .await;
        let info = check_with(Channel::Stable, &server.uri(), "vasilvestre/OneArrt")
            .await
            .unwrap();
        assert!(info.available);
        assert_eq!(info.latest_tag.as_deref(), Some("v9.9.9"));
        assert!(info.asset.is_some());
    }

    #[tokio::test]
    async fn check_treats_a_missing_release_as_no_update() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/repos/vasilvestre/OneArrt/releases/latest"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;
        let info = check_with(Channel::Stable, &server.uri(), "vasilvestre/OneArrt")
            .await
            .unwrap();
        assert!(!info.available);
        assert!(info.latest_tag.is_none());
        assert!(info.message.is_some());
    }
}
