use base64::{engine::general_purpose::STANDARD, Engine};
use ed25519_dalek::{pkcs8::DecodePublicKey, Signature, VerifyingKey};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    ffi::{CString, OsStr},
    fs::{self, File},
    io,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};

const CATALOG_URL: &str = "https://getartcraft.com/launcher-catalog.toml";
const CATALOG_KEY: &str = "-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEArvYP9xTYyIXT+nJ3kRzhHtkTqbC1UnDCHPvO8iP/qRs=\n-----END PUBLIC KEY-----\n";

#[derive(Deserialize)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub repo: String,
    bundle: String,
    team: Option<String>,
    #[serde(default)]
    former_bundles: Vec<String>,
}

impl Entry {
    fn matches(&self, identity: &str) -> bool {
        self.bundle == identity || self.former_bundles.iter().any(|former| former == identity)
    }
}

pub fn entries() -> &'static [Entry] {
    static ENTRIES: OnceLock<Vec<Entry>> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        serde_json::from_str(include_str!("../suite-catalog.json")).expect("Suite catalog")
    })
}

#[derive(Clone, Deserialize)]
struct BundleInfo {
    #[serde(rename = "CFBundleIdentifier")]
    id: String,
    #[serde(rename = "CFBundleShortVersionString", default)]
    version: String,
}

fn bundle_info(path: &Path) -> Option<BundleInfo> {
    if path.extension() != Some(OsStr::new("app")) {
        return None;
    }
    plist::from_file(path.join("Contents/Info.plist")).ok()
}

#[derive(Clone)]
pub struct Installed {
    pub path: PathBuf,
    pub version: String,
}

fn native_paths() -> impl Iterator<Item = (PathBuf, bool)> {
    let home = crate::model::home();
    let registry = home.join("Library/Application Support/ArtCraft Launcher/installed.json");
    let registered = fs::read(registry)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    let registered_paths: Vec<_> = registered
        .as_ref()
        .and_then(|data| data.get("apps")?.as_object())
        .into_iter()
        .flat_map(|apps| apps.values())
        .filter_map(|value| value.get("path")?.as_str().map(PathBuf::from))
        .filter(|path| path.is_absolute())
        .collect();

    let standard_paths = [PathBuf::from("/Applications"), home.join("Applications")]
        .into_iter()
        .flat_map(|directory| {
            fs::read_dir(directory)
                .into_iter()
                .flatten()
                .flatten()
                .map(|item| item.path())
        });
    registered_paths
        .into_iter()
        .map(|path| (path, true))
        .chain(standard_paths.map(|path| (path, false)))
}

pub fn discover(tools: &[crate::model::Tool]) -> HashMap<String, Vec<Installed>> {
    let custom = tools.iter().filter_map(|tool| match &tool.kind {
        crate::model::ToolKind::MacApp(path) => Some(path.clone()),
        _ => None,
    });
    inventory(native_paths().map(|(path, _)| path).chain(custom))
}

pub fn workspace_apps() -> impl Iterator<Item = PathBuf> {
    native_paths().filter_map(|(path, registered)| {
        let assistant = path.file_stem().and_then(|name| name.to_str()).is_some_and(|name| {
            matches!(name, "Claude" | "Claude Desktop" | "Codex" | "ChatGPT")
                || crate::craft_apps::local_editor_titled(name).is_some()
        });
        (registered || assistant || is_craft_app(&path)).then_some(path)
    })
}

pub fn is_craft_app(path: &Path) -> bool {
    let Some(name) = path.file_stem() else { return false; };
    let name = name.to_string_lossy().to_lowercase();
    let conventional = name.contains("craft") && name != "studiocraft" && !name.ends_with("launcher");
    conventional || bundle_info(path)
        .is_some_and(|info| entries().iter().any(|entry| entry.matches(&info.id)))
}

pub fn library_entry(tool: &crate::model::Tool) -> Option<&'static Entry> {
    match &tool.kind {
        crate::model::ToolKind::Craft(id) => entries().iter().find(|entry| entry.id == *id),
        crate::model::ToolKind::MacApp(path) => {
            let bundle = bundle_info(path)?;
            entries().iter().find(|entry| entry.matches(&bundle.id))
        }
        _ => None,
    }
}

fn inventory(paths: impl IntoIterator<Item = PathBuf>) -> HashMap<String, Vec<Installed>> {
    let mut installed: HashMap<String, Vec<Installed>> = HashMap::new();
    for path in paths {
        let Ok(path) = path.canonicalize() else {
            continue;
        };
        let Some(info) = bundle_info(&path) else {
            continue;
        };
        let Some(entry) = entries().iter().find(|entry| entry.matches(&info.id)) else {
            continue;
        };
        let copies = installed.entry(entry.id.clone()).or_default();
        if !copies.iter().any(|copy| copy.path == path) {
            copies.push(Installed {
                path,
                version: info.version,
            });
        }
    }
    installed
}

#[derive(Clone)]
pub struct Release {
    pub version: Version,
    pub published_at: Option<String>,
    pub package_name: String,
    pub notes_url: String,
    url: String,
    sha256: String,
}

impl Release {
    pub fn newer_than(&self, installed: &Installed) -> bool {
        Version::parse(&installed.version).is_ok_and(|version| version < self.version)
    }
}

#[derive(Deserialize)]
struct Feed {
    apps: Vec<FeedEntry>,
}

#[derive(Deserialize)]
struct FeedEntry {
    id: String,
    repo: String,
    releases: Option<Releases>,
}

#[derive(Deserialize)]
struct Releases {
    stable: Option<Stable>,
}

#[derive(Deserialize)]
struct Stable {
    tag: String,
    version: String,
    prerelease: bool,
    published_at: Option<String>,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    download_url: String,
    sha256: Option<String>,
}

pub fn releases() -> Result<HashMap<String, Release>, String> {
    let feed = curl(CATALOG_URL, 1024 * 1024, 20, None)?;
    let signature = curl(&format!("{CATALOG_URL}.sig"), 128, 20, None)?;
    parse_signed_catalog(&feed, &signature)
}

fn parse_signed_catalog(feed: &[u8], signature: &[u8]) -> Result<HashMap<String, Release>, String> {
    let invalid = |_| "ArtCraft katalog imzası doğrulanamadı.".to_owned();
    let key = VerifyingKey::from_public_key_pem(CATALOG_KEY).map_err(invalid)?;
    let encoded = std::str::from_utf8(signature)
        .map_err(|error| error.to_string())?
        .trim();
    let signature = STANDARD
        .decode(encoded)
        .map_err(|error| error.to_string())?;
    let signature = Signature::from_slice(&signature).map_err(|error| error.to_string())?;
    key.verify_strict(feed, &signature)
        .map_err(|error| error.to_string())?;
    let text = std::str::from_utf8(feed).map_err(|error| error.to_string())?;
    let document: Feed = toml::from_str(text).map_err(|error| error.to_string())?;
    Ok(document
        .apps
        .into_iter()
        .filter_map(|record| {
            let entry = entries()
                .iter()
                .find(|entry| entry.id == record.id && entry.repo == record.repo)?;
            Some((record.id, choose_dmg(entry, record.releases?.stable?)?))
        })
        .collect())
}

fn choose_dmg(entry: &Entry, stable: Stable) -> Option<Release> {
    entry.team.as_ref()?;
    let version = Version::parse(&stable.version).ok()?;
    if stable.prerelease
        || !version.pre.is_empty()
        || stable.tag.is_empty()
        || !stable
            .tag
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".-_".contains(&byte))
    {
        return None;
    }
    let tag = stable.tag;
    let arch = if cfg!(target_arch = "aarch64") {
        ["-arm64", "-aarch64"]
    } else {
        ["-x86_64", "-x64"]
    };
    stable
        .assets
        .into_iter()
        .filter_map(|asset| {
            let stem = asset.name.strip_suffix(".dmg")?;
            if !stem
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
            {
                return None;
            }
            let rank = if stem.ends_with("-universal") || stem.ends_with("_universal") {
                0
            } else if arch.iter().any(|suffix| stem.ends_with(suffix)) {
                1
            } else {
                return None;
            };
            let url = format!(
                "https://github.com/{}/releases/download/{}/{}",
                entry.repo, tag, asset.name
            );
            let sha256 = asset.sha256?;
            if asset.download_url != url
                || sha256.len() != 64
                || !sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
            {
                return None;
            }
            Some((
                rank,
                Release {
                    version: version.clone(),
                    published_at: stable.published_at.clone(),
                    package_name: asset.name,
                    notes_url: format!("https://github.com/{}/releases/tag/{tag}", entry.repo),
                    url,
                    sha256,
                },
            ))
        })
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, release)| release)
}

fn run(command: &mut Command) -> Result<Vec<u8>, String> {
    let output = command.output().map_err(|error| error.to_string())?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    let error = String::from_utf8_lossy(&output.stderr);
    Err(format!(
        "{}: {}",
        command.get_program().to_string_lossy(),
        error.trim()
    ))
}

fn curl_command(limit: u64, seconds: u32) -> Command {
    let mut command = Command::new("/usr/bin/curl");
    command
        .args([
            "-q",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "10",
        ])
        .arg("--max-time")
        .arg(seconds.to_string())
        .arg("--max-filesize")
        .arg(limit.to_string());
    command
}

fn curl(url: &str, limit: u64, seconds: u32, file: Option<&Path>) -> Result<Vec<u8>, String> {
    let mut command = curl_command(limit, seconds);
    command.arg("--fail");
    if let Some(file) = file {
        command.arg("--output").arg(file);
    }
    run(command.arg(url))
}

pub struct Readme {
    pub html: String,
    pub github_url: url::Url,
}

pub fn github_readme(repo: &str) -> Result<Option<Readme>, String> {
    let endpoint = format!("https://api.github.com/repos/{repo}/readme");
    let Some(metadata) = readme_response(&endpoint, "application/vnd.github+json")? else {
        return Ok(None);
    };
    #[derive(Deserialize)]
    struct Response {
        html_url: String,
        download_url: String,
    }
    let data: Response =
        serde_json::from_slice(&metadata).map_err(|_| "GitHub README yanıtı okunamadı.")?;
    let github_url = github_file_url(&data.html_url, "github.com", &format!("/{repo}/blob/"))?;
    let raw_url = github_file_url(
        &data.download_url,
        "raw.githubusercontent.com",
        &format!("/{repo}/"),
    )?;
    let Some(html) = readme_response(&endpoint, "application/vnd.github.html+json")? else {
        return Ok(None);
    };
    let rendered = String::from_utf8(html).map_err(|_| "README metin biçimi okunamadı.")?;
    let html = crate::suite_readme::render_document(&rendered, &github_url, &raw_url)?;
    Ok(Some(Readme { html, github_url }))
}

fn github_file_url(value: &str, host: &str, prefix: &str) -> Result<url::Url, String> {
    let url = url::Url::parse(value).map_err(|_| "README bağlantısı geçersiz.")?;
    if url.scheme() != "https"
        || url.host_str() != Some(host)
        || !url
            .path()
            .to_lowercase()
            .starts_with(&prefix.to_lowercase())
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("README bağlantısı kayıtlı GitHub deposuyla eşleşmiyor.".into());
    }
    Ok(url)
}

fn readme_response(endpoint: &str, accept: &str) -> Result<Option<Vec<u8>>, String> {
    let output = run(curl_command(1024 * 1024, 15).args([
        "--user-agent",
        "StudioCraft",
        "--header",
        &format!("Accept: {accept}"),
        "--write-out",
        "\n%{http_code}",
        endpoint,
    ]))
    .map_err(|_| "GitHub’a bağlanılamadı veya README dosyası çok büyük.".to_owned())?;
    let split = output
        .iter()
        .rposition(|byte| *byte == b'\n')
        .ok_or("GitHub yanıtı okunamadı.")?;
    match &output[split + 1..] {
        b"404" => Ok(None),
        b"403" | b"429" => Err("GitHub istek sınırına ulaşıldı veya depoya erişilemedi.".into()),
        b"200" => Ok(Some(output[..split].to_vec())),
        _ => Err("GitHub README isteğini tamamlayamadı.".into()),
    }
}

struct Mount(PathBuf);

impl Drop for Mount {
    fn drop(&mut self) {
        let _ = run(Command::new("/usr/bin/hdiutil").arg("detach").arg(&self.0)).or_else(|_| {
            run(Command::new("/usr/bin/hdiutil")
                .args(["detach", "-force"])
                .arg(&self.0))
        });
    }
}

fn verify_bundle(path: &Path, entry: &Entry) -> Result<(), String> {
    let info = bundle_info(path)
        .filter(|info| entry.matches(&info.id))
        .ok_or("Uygulama paketinin kimliği Suite kaydıyla eşleşmiyor.")?;
    let team = entry
        .team
        .as_ref()
        .ok_or("Bu uygulama için doğrulanmış bir macOS yayıncısı kayıtlı değil.")?;
    let requirement = format!(
        "=anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists \
        and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU]=\"{team}\" \
        and identifier \"{}\"", info.id
    );
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict", "--test-requirement"])
        .arg(requirement)
        .arg(path))?;
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(path))?;
    Ok(())
}

fn file_identity(path: &Path) -> Result<(u64, u64), String> {
    let metadata = fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if !metadata.is_dir() {
        return Err("Hedef bir macOS uygulama paketi değil.".into());
    }
    Ok((metadata.dev(), metadata.ino()))
}

pub fn install(
    entry: &Entry,
    release: &Release,
    installed: Option<&Installed>,
    status: impl Fn(&str),
) -> Result<PathBuf, String> {
    install_in(
        entry,
        release,
        installed,
        &crate::model::home().join("Applications"),
        status,
    )
}

fn install_in(
    entry: &Entry,
    release: &Release,
    installed: Option<&Installed>,
    directory: &Path,
    status: impl Fn(&str),
) -> Result<PathBuf, String> {
    let target = installed.map_or_else(
        || directory.join(format!("{}.app", entry.title)),
        |app| app.path.clone(),
    );
    let current = if let Some(app) = installed {
        if !release.newer_than(app) {
            return Err("Kurulu sürüm için daha yeni bir paket bulunamadı.".into());
        }
        if crate::host::app_running(&target) {
            return Err("Güncellemeden önce uygulamayı kapat.".into());
        }
        verify_bundle(&target, entry)?;
        Some(file_identity(&target)?)
    } else {
        None
    };
    let parent = target.parent().ok_or("Kurulum klasörü bulunamadı.")?;
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let staging = tempfile::Builder::new()
        .prefix(".studiocraft-")
        .tempdir_in(parent)
        .map_err(|error| format!("Kurulum klasörüne yazılamadı. {error}"))?;
    let dmg = staging.path().join("release.dmg");
    status("İndiriliyor");
    curl(&release.url, 2 * 1024 * 1024 * 1024, 900, Some(&dmg))?;
    status("Paket doğrulanıyor");
    let mut data = File::open(&dmg).map_err(|error| error.to_string())?;
    let mut hash = Sha256::new();
    io::copy(&mut data, &mut hash).map_err(|error| error.to_string())?;
    if !format!("{:x}", hash.finalize()).eq_ignore_ascii_case(&release.sha256) {
        return Err("DMG dosyası yayımlanan SHA-256 özetiyle eşleşmiyor.".into());
    }

    let mount_path = staging.path().join("volume");
    fs::create_dir(&mount_path).map_err(|error| error.to_string())?;
    run(Command::new("/usr/bin/hdiutil")
        .args([
            "attach",
            "-readonly",
            "-nobrowse",
            "-noautoopen",
            "-mountpoint",
        ])
        .arg(&mount_path)
        .arg(&dmg))?;
    let mount = Mount(mount_path);
    let source = fs::read_dir(&mount.0)
        .map_err(|error| error.to_string())?
        .flatten()
        .filter(|item| item.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|item| item.path())
        .find(|path| bundle_info(path).is_some_and(|info| entry.matches(&info.id)))
        .ok_or("DMG içinde beklenen uygulama paketi bulunamadı.")?;
    let prepared = staging.path().join("Prepared.app");
    run(Command::new("/usr/bin/ditto")
        .args(["--norsrc", "--noextattr", "--qtn"])
        .arg(&source)
        .arg(&prepared))?;
    drop(mount);
    verify_bundle(&prepared, entry)?;
    run(Command::new("/usr/sbin/spctl")
        .args(["--assess", "--type", "execute"])
        .arg(&prepared))?;
    let info = bundle_info(&prepared).ok_or("Uygulamanın sürüm bilgisi okunamadı.")?;
    if Version::parse(&info.version).ok().as_ref() != Some(&release.version) {
        return Err("DMG içindeki uygulama sürümü katalogla eşleşmiyor.".into());
    }
    status("Kuruluyor");
    if let Some(identity) = current {
        if file_identity(&target)? != identity
            || bundle_info(&target).map(|info| info.version).as_deref()
                != installed.map(|app| app.version.as_str())
        {
            return Err(
                "Kurulu kopya işlem sırasında değişti. Kataloğu yenileyip tekrar dene.".into(),
            );
        }
        if crate::host::app_running(&target) {
            return Err("Güncellemeden önce uygulamayı kapat.".into());
        }
    }

    replace_bundle(&prepared, &target, current.is_some())?;
    Ok(target)
}

fn replace_bundle(source: &Path, target: &Path, update: bool) -> Result<(), String> {
    let source = CString::new(source.as_os_str().as_bytes()).map_err(|error| error.to_string())?;
    let target = CString::new(target.as_os_str().as_bytes()).map_err(|error| error.to_string())?;
    let flags = if update {
        libc::RENAME_SWAP
    } else {
        libc::RENAME_EXCL
    };
    // Same-volume staging makes the installation or replacement atomic.
    if unsafe { libc::renamex_np(source.as_ptr(), target.as_ptr(), flags) } == 0 {
        Ok(())
    } else {
        Err(format!(
            "Uygulama yerine taşınamadı. {}",
            io::Error::last_os_error()
        ))
    }
}

pub fn trash(entry: &Entry, installed: &Installed) -> Result<(), String> {
    let path = &installed.path;
    if !bundle_info(path)
        .is_some_and(|info| entry.matches(&info.id) && installed.version == info.version)
    {
        return Err("Kurulu kopya değişti. Kataloğu yenileyip tekrar dene.".into());
    }
    if crate::host::app_running(path) {
        return Err("Çöp Sepeti’ne taşımadan önce uygulamayı kapat.".into());
    }
    crate::host::trash_app(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(path: &Path, identity: &str, version: &str) {
        let contents = path.join("Contents");
        fs::create_dir_all(&contents).unwrap();
        let info = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
            <plist version="1.0"><dict>
            <key>CFBundleIdentifier</key><string>{identity}</string>
            <key>CFBundleShortVersionString</key><string>{version}</string>
            </dict></plist>"#
        );
        fs::write(contents.join("Info.plist"), info).unwrap();
    }

    #[test]
    fn recognizes_renamed_bundles_and_deduplicates_registered_paths() {
        let root = tempfile::tempdir().unwrap();
        let wordcraft = root.path().join("Renamed.app");
        fixture(&wordcraft, "ai.storyteller.wordcraft", "0.19.1");
        let impostor = root.path().join("WordCraft.app");
        fixture(&impostor, "com.example.other", "1.0.0");
        let installed = inventory([wordcraft.clone(), impostor, wordcraft]);
        assert_eq!(installed["wordcraft"].len(), 1);
        assert_eq!(installed["wordcraft"][0].version, "0.19.1");
    }

    #[test]
    fn publishes_without_overwriting_and_swaps_an_update() {
        let root = tempfile::tempdir().unwrap();
        let staged = root.path().join("Staged.app");
        let target = root.path().join("Target.app");
        fixture(&staged, "ai.storyteller.wordcraft", "0.20.0");
        fixture(&target, "ai.storyteller.wordcraft", "0.19.1");
        assert!(replace_bundle(&staged, &target, false).is_err());
        assert_eq!(bundle_info(&target).unwrap().version, "0.19.1");
        replace_bundle(&staged, &target, true).unwrap();
        assert_eq!(bundle_info(&target).unwrap().version, "0.20.0");
        assert_eq!(bundle_info(&staged).unwrap().version, "0.19.1");
    }

    #[test]
    fn rejects_unsigned_metadata() {
        let bogus_signature = STANDARD.encode([0; 64]);
        assert!(parse_signed_catalog(b"apps=[]", bogus_signature.as_bytes()).is_err());
    }

    #[test]
    #[ignore = "downloads and installs a real release into an isolated temporary directory"]
    fn installs_and_updates_notarized_materialcraft_from_the_live_catalog() {
        let entry = entries()
            .iter()
            .find(|entry| entry.id == "materialcraft")
            .unwrap();
        let releases = releases().unwrap();
        assert!(releases.len() >= 15);
        let release = &releases[&entry.id];
        let root = tempfile::tempdir().unwrap();
        let older = Release {
            version: Version::new(0, 4, 0),
            published_at: None,
            package_name: "materialcraft-0.4.0-macos-universal.dmg".into(),
            notes_url: "https://github.com/storytold/materialcraft/releases/tag/v0.4.0".into(),
            url: "https://github.com/storytold/materialcraft/releases/download/v0.4.0/materialcraft-0.4.0-macos-universal.dmg".into(),
            sha256: "3c82d997a6367b2fc595b910cf9869f8c2ac019f39f35a4723c820d15a4f3a8e".into(),
        };
        let path = install_in(entry, &older, None, root.path(), |status| {
            eprintln!("{status}")
        })
        .unwrap();
        assert_eq!(
            bundle_info(&path).unwrap().version,
            older.version.to_string()
        );
        let installed = Installed {
            path: path.clone(),
            version: older.version.to_string(),
        };
        let updated = install_in(entry, release, Some(&installed), root.path(), |status| {
            eprintln!("{status}")
        })
        .unwrap();
        assert_eq!(updated, path);
        verify_bundle(&updated, entry).unwrap();
        assert_eq!(
            bundle_info(&updated).unwrap().version,
            release.version.to_string()
        );
    }
}
