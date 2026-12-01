use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs, io,
    io::Write,
    path::{Path, PathBuf},
};

pub const NOTES: &str = "studio-notes";

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum ToolKind {
    Notes,
    MacApp(PathBuf),
    Web(String),
    Html(PathBuf),
    Craft(String),
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Tool {
    pub id: String,
    pub title: String,
    pub kind: ToolKind,
}

impl Tool {
    pub fn new(title: String, kind: ToolKind) -> Self {
        let id = match &kind {
            ToolKind::Notes => NOTES.into(),
            ToolKind::MacApp(path) => Self::mac_id(path),
            ToolKind::Web(url) => format!("web:{url}"),
            ToolKind::Html(path) => format!("html:{}", path.display()),
            ToolKind::Craft(id) => format!("craft:{id}"),
        };
        Self { id, title, kind }
    }

    pub fn mac_id(path: &Path) -> String {
        format!("app:{}", path.display())
    }

    pub fn description(&self) -> &'static str {
        match &self.kind {
            ToolKind::Notes => "Yerleşik metin editörü",
            ToolKind::MacApp(_) => "Mac uygulaması",
            ToolKind::Web(_) => "Web uygulaması",
            ToolKind::Html(_) => "Yerel web uygulaması",
            ToolKind::Craft(id) if id == "craft-anything" => "Web dosya inceleyicisi",
            ToolKind::Craft(id) if id == "spine-studio" => "Pixi Editor’dan taşınan 2B iskelet editörü",
            ToolKind::Craft(id) if id == "bitmapfontcraft" => "Fonttan bitmap font üreten editör",
            ToolKind::Craft(id) if id == "translationcraft" => "i18next çeviri editörü",
            ToolKind::Craft(_) => "Craft editörü",
        }
    }

    pub fn is_embeddable(&self) -> bool {
        matches!(self.kind, ToolKind::Notes) || (
            cfg!(target_os = "macos") && matches!(self.kind, ToolKind::Web(_) | ToolKind::Html(_) | ToolKind::Craft(_))
        )
    }
}

#[derive(Serialize, Deserialize)]
pub struct Workspace {
    pub id: u64,
    pub enabled: Vec<String>,
    pub tabs: Vec<String>,
    pub selected: Option<String>,
    pub folder: Option<PathBuf>,
    pub notes: String,
    #[serde(default)]
    pub default_craft: Option<String>,
    #[serde(default)]
    pub github_repository: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    github_repositories: BTreeMap<PathBuf, String>,
}

impl Default for Workspace {
    fn default() -> Self {
        Self {
            id: 1, enabled: vec![NOTES.into()], tabs: Vec::new(), selected: None,
            folder: None, notes: String::new(), default_craft: None,
            github_repository: None, github_repositories: BTreeMap::new(),
        }
    }
}

impl Workspace {
    pub fn select_folder(&mut self, folder: PathBuf) -> bool {
        let folder = folder.canonicalize().unwrap_or(folder);
        let previous = self.folder.as_ref().map(|path| path.canonicalize().unwrap_or_else(|_| path.clone()));
        if previous.as_ref() == Some(&folder) {
            return false;
        }
        if let Some(previous) = previous {
            if let Some(repo) = self.github_repository.take() {
                self.github_repositories.insert(previous, repo);
            }
            self.github_repository = self.github_repositories.remove(&folder);
        }
        self.folder = Some(folder);
        true
    }

    pub fn open(&mut self, id: &str) {
        if !self.tabs.iter().any(|tab| tab == id) {
            self.tabs.push(id.to_owned());
        }
        self.selected = Some(id.to_owned());
    }

    pub fn close(&mut self, id: &str) {
        self.tabs.retain(|tab| tab != id);
        if self.selected.as_deref() == Some(id) {
            self.selected = self.tabs.last().cloned();
        }
    }

    pub fn disable(&mut self, id: &str) {
        self.close(id);
        self.enabled.retain(|tool| tool != id);
    }
}

#[derive(Default, Serialize, Deserialize)]
pub struct Settings {
    workspace: Workspace,
    pub tools: Vec<Tool>,
    #[serde(default)]
    pub sidebar_collapsed: bool,
    #[serde(skip)]
    legacy_backup: Option<Vec<u8>>,
}

#[derive(Deserialize)]
struct LegacySettings {
    workspaces: Vec<Workspace>,
    current: u64,
    tools: Vec<Tool>,
}

impl Settings {
    pub fn read(path: &Path) -> Result<Self, String> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error.to_string()),
        };
        match serde_json::from_slice(&bytes) {
            Ok(settings) => Ok(settings),
            Err(current_error) => {
                let previous: LegacySettings = serde_json::from_slice(&bytes)
                    .map_err(|_| current_error.to_string())?;
                let legacy_backup = (previous.workspaces.len() > 1).then_some(bytes);
                let workspace = previous.workspaces.into_iter().find(|workspace| workspace.id == previous.current)
                    .ok_or("Etkin stüdyo bulunamadı.")?;
                Ok(Self { workspace, tools: previous.tools, legacy_backup, sidebar_collapsed: false })
            }
        }
    }

    pub fn save(&mut self, path: &Path) -> io::Result<()> {
        fs::create_dir_all(path.parent().expect("settings must have a parent"))?;
        if let Some(bytes) = &self.legacy_backup {
            let backup = path.with_extension("legacy.json");
            match fs::OpenOptions::new().write(true).create_new(true).open(&backup) {
                Ok(mut file) => {
                    if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
                        let _ = fs::remove_file(&backup);
                        return Err(error);
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists && fs::read(&backup)? == *bytes => {}
                Err(error) => return Err(error),
            }
            self.legacy_backup = None;
        }
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&temp, serde_json::to_vec_pretty(self).map_err(io::Error::other)?)?;
        fs::rename(&temp, path).inspect_err(|_| { let _ = fs::remove_file(&temp); })
    }

    pub fn workspace(&self) -> &Workspace {
        &self.workspace
    }

    pub fn workspace_mut(&mut self) -> &mut Workspace {
        &mut self.workspace
    }
}

pub fn state_path() -> PathBuf {
    if let Some(path) = std::env::var_os("STUDIOCRAFT_STATE_PATH") {
        if Path::new(&path).is_absolute() {
            return PathBuf::from(path);
        }
    }
    #[cfg(target_os = "macos")]
    let root = home().join("Library/Application Support");
    #[cfg(target_os = "windows")]
    let root = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(home);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let root = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".config"));
    root.join("StudioCraft/workspaces.json")
}

pub(crate) fn home() -> PathBuf {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

pub fn mac_tool(path: PathBuf) -> Option<Tool> {
    if !path.is_dir() || path.extension()?.to_str()? != "app" { return None; }
    let path = path.canonicalize().ok()?;
    let title = path.file_stem()?.to_string_lossy().into_owned();
    Some(Tool::new(title, ToolKind::MacApp(path)))
}

pub fn discover(custom: &[Tool]) -> Vec<Tool> {
    let mut tools: BTreeMap<String, Tool> = custom.iter().cloned().map(|tool| (tool.id.clone(), tool)).collect();
    let notes = Tool::new("Stüdyo notları".into(), ToolKind::Notes);
    tools.insert(notes.id.clone(), notes);
    for (app, _) in crate::craft_apps::installed() {
        let tool = Tool::new(app.title, ToolKind::Craft(app.id));
        tools.insert(tool.id.clone(), tool);
    }
    #[cfg(target_os = "macos")]
    {
        for path in crate::suite::workspace_apps() {
            if let Some(tool) = mac_tool(path) {
                tools.entry(tool.id.clone()).or_insert(tool);
            }
        }
    }
    let mut tools: Vec<_> = tools.into_values().collect();
    tools.sort_by_key(|tool| (tool.id != NOTES, tool.title.to_lowercase()));
    tools
}

pub fn web_url(value: &str) -> Result<String, &'static str> {
    let url = url::Url::parse(value.trim()).map_err(|_| "Tam bir web adresi gir.")?;
    let loopback = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    let valid = url.host_str().is_some() && (url.scheme() == "https" || (loopback && url.scheme() == "http"));
    if !valid || !url.username().is_empty() || url.password().is_some() {
        return Err("HTTPS adresi veya bu bilgisayarda çalışan bir yerel adres gir.");
    }
    Ok(url.to_string())
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn migrates_the_active_workspace_and_preserves_the_previous_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspaces.json");
        let legacy = br#"{
            "workspaces": [
                {"id": 1, "title": "Old", "template": "Personal", "enabled": [], "tabs": [], "notes": "Archived"},
                {"id": 4, "title": "Current", "template": "Sound", "enabled": ["studio-notes"], "tabs": ["studio-notes"],
                 "selected": "studio-notes", "folder": "/tmp/StudioCraft Project", "notes": "Active", "default_craft": "craft:soundcraft"}
            ],
            "current": 4, "next_id": 5, "tools": []
        }"#;
        fs::write(&path, legacy).unwrap();
        let mut settings = Settings::read(&path).unwrap();
        assert_eq!(settings.workspace().id, 4);
        assert_eq!(settings.workspace().notes, "Active");
        assert_eq!(settings.workspace().default_craft.as_deref(), Some("craft:soundcraft"));
        settings.save(&path).unwrap();
        assert_eq!(fs::read(path.with_extension("legacy.json")).unwrap(), legacy);
        let stored: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert!(stored.get("workspaces").is_none());
        assert_eq!(Settings::read(&path).unwrap().workspace().notes, "Active");
    }

    #[test]
    fn keeps_manual_repository_links_with_their_project_folders() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first");
        let second = dir.path().join("second");
        fs::create_dir(&first).unwrap();
        fs::create_dir(&second).unwrap();

        let mut workspace = Workspace::default();
        assert!(workspace.select_folder(first.clone()));
        workspace.github_repository = Some("studio/first".into());
        assert!(!workspace.select_folder(first.clone()));
        assert!(workspace.select_folder(second.clone()));
        assert!(workspace.github_repository.is_none());
        workspace.github_repository = Some("studio/second".into());
        assert!(workspace.select_folder(first));
        assert_eq!(workspace.github_repository.as_deref(), Some("studio/first"));
        assert!(workspace.select_folder(second));
        assert_eq!(workspace.github_repository.as_deref(), Some("studio/second"));
    }
}
