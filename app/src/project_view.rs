use crate::{
    design::*,
    host,
    model::{ToolKind, Workspace},
    project_git, Page, Studio,
};
use eframe::egui::{self, Frame, Margin, Stroke};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
};

type ResultMessage<T> = Result<T, String>;

enum Load<T> {
    Idle,
    Loading(mpsc::Receiver<ResultMessage<T>>),
    Done(ResultMessage<T>),
}

impl<T: Send + 'static> Load<T> {
    fn start(
        &mut self,
        ctx: &egui::Context,
        read: impl FnOnce() -> ResultMessage<T> + Send + 'static,
    ) {
        let (send, receive) = mpsc::channel();
        let ctx = ctx.clone();
        *self = Self::Loading(receive);
        thread::spawn(move || {
            let _ = send.send(read());
            ctx.request_repaint();
        });
    }

    fn poll(&mut self) {
        if let Self::Loading(receive) = self {
            match receive.try_recv() {
                Ok(result) => *self = Self::Done(result),
                Err(mpsc::TryRecvError::Disconnected) => {
                    *self = Self::Done(Err("Okuma tamamlanamadı.".into()))
                }
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Tab {
    #[default]
    Files,
    Git,
}

pub struct ProjectView {
    key: Option<(u64, Option<PathBuf>)>,
    tab: Tab,
    directory: PathBuf,
    selected: Option<PathBuf>,
    files: Load<Vec<FileRow>>,
    git: Load<project_git::Snapshot>,
}

impl Default for ProjectView {
    fn default() -> Self {
        Self {
            key: None,
            tab: Tab::Files,
            directory: PathBuf::new(),
            selected: None,
            files: Load::Idle,
            git: Load::Idle,
        }
    }
}

struct FileRow {
    name: String,
    relative: PathBuf,
    folder: bool,
    blocked: bool,
    detail: String,
}

pub(crate) fn confined_path(root: &Path, relative: &Path) -> io::Result<PathBuf> {
    let base = root.canonicalize()?;
    let path = base.join(relative).canonicalize()?;
    if !path.starts_with(&base) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Bağlantı proje klasörünün dışına çıkıyor.",
        ));
    }
    Ok(path)
}

fn read_folder(root: &Path, relative: &Path) -> ResultMessage<Vec<FileRow>> {
    let read = || -> io::Result<_> {
        let folder = confined_path(root, relative)?;
        let base = root.canonicalize()?;
        let mut rows = Vec::new();
        for entry in fs::read_dir(folder)? {
            let Ok(entry) = entry else {
                continue;
            };
            let name = entry.file_name();
            if name == ".git" {
                continue;
            }
            let path = entry.path();
            let metadata = entry.file_type().ok().and_then(|kind| {
                if kind.is_symlink() {
                    let target = path.canonicalize().ok()?;
                    if !target.starts_with(&base) {
                        return None;
                    }
                    fs::metadata(&target).ok()
                } else {
                    entry.metadata().ok()
                }
            });
            let folder = metadata.as_ref().is_some_and(|data| data.is_dir());
            let file = metadata.as_ref().is_some_and(|data| data.is_file());
            let detail = if folder {
                "Klasör".into()
            } else if file {
                let size = metadata.as_ref().unwrap().len();
                if size >= 1024 * 1024 {
                    format!("{:.1} MB", size as f64 / (1024.0 * 1024.0))
                } else if size >= 1024 {
                    format!("{:.1} KB", size as f64 / 1024.0)
                } else {
                    format!("{size} B")
                }
            } else {
                "Açılamıyor".into()
            };
            rows.push(FileRow {
                name: name.to_string_lossy().into_owned(),
                relative: relative.join(name),
                folder,
                blocked: !folder && !file,
                detail,
            });
        }
        rows.sort_by_cached_key(|row| (!row.folder, row.name.to_lowercase(), row.relative.clone()));
        Ok(rows)
    };
    read().map_err(|error| format!("Klasör okunamadı. {error}"))
}

struct Opener {
    id: String,
    title: String,
    editor: String,
}

fn suggested<'a>(path: &Path, openers: &'a [Opener]) -> Option<&'a Opener> {
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let preferred = match ext.as_str() {
        "docx" | "odt" | "rtf" => "wordcraft",
        "svg" | "svgz" | "ai" | "vcraft" => "vectorcraft",
        "scraft" | "wav" | "mp3" | "flac" | "aiff" | "mid" | "midi" => "soundcraft",
        "ecproj" | "ecprojx" => "effectcraft",
        "spinepack" => "spine-studio",
        "ttf" | "otf" | "woff" | "woff2" | "ttc" | "otc" | "bfcraft" => "bitmapfontcraft",
        "json" => "translationcraft",
        "png" | "jpeg" | "jpg" | "webp" | "heic" | "tiff" => "photocraft",
        "pdf" => "pdfcraft",
        "cany" => "craft-anything",
        _ => "craft-anything",
    };
    openers
        .iter()
        .find(|app| app.editor == preferred)
        .or_else(|| {
            openers
                .iter()
                .find(|app| app.title.eq_ignore_ascii_case("Craft Anything"))
        })
        .or_else(|| openers.iter().find(|app| app.id == "craft:craft-anything"))
        .or_else(|| openers.first())
}

enum Action {
    Browse(PathBuf),
    Open(PathBuf, String),
    Default(Option<String>),
    EditRepository,
    Reveal(PathBuf),
    Visit(String),
}

impl Studio {
    fn project_openers(&self) -> Vec<Opener> {
        self.tools.iter().filter_map(|tool| {
            let editor = match &tool.kind {
                #[cfg(target_os = "macos")]
                ToolKind::MacApp(path) if path.is_dir() => {
                    if let Some(editor) = crate::craft_apps::local_editor_titled(&tool.title) {
                        editor.id.to_owned()
                    } else if let Some(entry) = crate::suite::library_entry(tool) {
                        entry.id.clone()
                    } else if crate::suite::is_craft_app(path) {
                        String::new()
                    } else {
                        return None;
                    }
                }
                ToolKind::Craft(id) => {
                    #[cfg(target_os = "macos")]
                    if self.installed_editor(id).is_some() {
                        return None;
                    }
                    id.clone()
                }
                _ => return None,
            };
            Some(Opener { id: tool.id.clone(), title: tool.title.clone(), editor })
        }).collect()
    }

    pub(crate) fn show_project(&mut self) {
        if self.page != Page::Home {
            self.project.files = Load::Idle;
            self.project.git = Load::Idle;
            self.page = Page::Home;
        }
    }

    pub(crate) fn project_page(&mut self, ui: &mut egui::Ui) {
        let openers = self.project_openers();
        let default = self
            .state
            .workspace()
            .default_craft
            .as_deref()
            .and_then(|id| {
                openers.iter().find(|app| app.id == id).or_else(|| {
                    openers.iter().find(|app| id.strip_prefix("craft:") == Some(app.editor.as_str()))
                })
            })
            .map(|app| app.id.clone());
        if let Some(action) =
            self.project
                .ui(ui, self.state.workspace(), &openers, default.as_deref())
        {
            match action {
                Action::Browse(directory) => {
                    self.project.directory = directory;
                    self.project.selected = None;
                    self.project.files = Load::Idle;
                }
                Action::Default(id) => {
                    self.state.workspace_mut().default_craft = id;
                    self.dirty = true;
                }
                Action::EditRepository => self.repository_dialog(),
                Action::Reveal(path) => self.record(host::show(path), ""),
                Action::Visit(url) => self.record(host::show(url), ""),
                Action::Open(relative, id) => {
                    let Some(root) = self.state.workspace().folder.as_deref() else {
                        return;
                    };
                    let path = match confined_path(root, &relative) {
                        Ok(path) if path.is_file() => path,
                        _ => {
                            self.notice = Some("Dosya artık proje klasöründe açılamıyor.".into());
                            self.project.files = Load::Idle;
                            return;
                        }
                    };
                    if let Some(tool) = self.tools.iter().find(|tool| tool.id == id).cloned() {
                        self.open_tool_document(&tool, Some(&path));
                    }
                }
            }
            ui.ctx().request_repaint();
        }
    }
}

impl ProjectView {
    pub(crate) fn refresh_git(&mut self) {
        self.git = Load::Idle;
    }

    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        workspace: &Workspace,
        openers: &[Opener],
        default: Option<&str>,
    ) -> Option<Action> {
        let key = (workspace.id, workspace.folder.clone());
        if self.key.as_ref() != Some(&key) {
            *self = Self {
                key: Some(key),
                ..Self::default()
            };
        }
        let mut action = None;
        ui.label(label("Stüdyo görünümü", 29.0, TEXT).strong());
        ui.add_space(3.0);
        Frame::new()
            .fill(PANEL)
            .stroke(Stroke::new(1.0_f32, LINE))
            .corner_radius(10)
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::Vec2::splat(23.0), egui::Sense::hover());
                    icon(ui.painter(), Icon::Folder, rect.center(), 21.0, ACCENT);
                    let title = workspace
                        .folder
                        .as_deref()
                        .map(|path| {
                            path.file_name()
                                .unwrap_or(path.as_os_str())
                                .to_string_lossy()
                        })
                        .unwrap_or_else(|| "Proje klasörü seçilmedi".into());
                    ui.add(egui::Label::new(label(title, 18.0, TEXT).strong()).truncate());
                    if let Some(folder) = workspace.folder.as_ref().filter(|path| path.is_dir()) {
                        if ui.add(button("Finder’da aç")).clicked() {
                            action = Some(Action::Reveal(folder.clone()));
                        }
                    }
                });
                if let Some(folder) = &workspace.folder {
                    let path = folder.display().to_string();
                    ui.add(egui::Label::new(label(&path, 12.0, MUTE)).truncate())
                        .on_hover_text(path);
                } else {
                    ui.label(label(
                        "Başlamak için kenar çubuğundaki Proje klasörü seç düğmesini kullan.",
                        13.0,
                        MUTE,
                    ));
                }
            });
        ui.add_space(14.0);
        if ui.available_width() >= 800.0 {
            ui.spacing_mut().item_spacing.x = 16.0;
            ui.columns(2, |columns| {
                let [files, git] = columns else {
                    unreachable!()
                };
                files.label(label("Proje dosyaları", 18.0, TEXT).strong());
                files.separator();
                self.files_ui(files, workspace, openers, default, &mut action);
                git.label(label("Git ve GitHub", 18.0, TEXT).strong());
                git.separator();
                self.git_ui(git, workspace, &mut action);
            });
        } else {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.tab, Tab::Files, "Proje dosyaları");
                ui.selectable_value(&mut self.tab, Tab::Git, "Git ve GitHub");
            });
            ui.separator();
            match self.tab {
                Tab::Files => self.files_ui(ui, workspace, openers, default, &mut action),
                Tab::Git => self.git_ui(ui, workspace, &mut action),
            }
        }
        action
    }

    fn files_ui(
        &mut self,
        ui: &mut egui::Ui,
        workspace: &Workspace,
        openers: &[Opener],
        default: Option<&str>,
        action: &mut Option<Action>,
    ) {
        let Some(root) = &workspace.folder else {
            ui.label(label(
                "Dosyalar seçilen klasörün kökünden listelenir.",
                13.0,
                MUTE,
            ));
            return;
        };
        if matches!(self.files, Load::Idle) {
            let (root, directory) = (root.clone(), self.directory.clone());
            self.files
                .start(ui.ctx(), move || read_folder(&root, &directory));
        }
        self.files.poll();
        let chosen = default.and_then(|id| openers.iter().find(|app| app.id == id));
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("default_craft")
                .width(205.0)
                .selected_text(chosen.map_or("Dosya türüne göre", |app| app.title.as_str()))
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(chosen.is_none(), "Dosya türüne göre")
                        .clicked()
                    {
                        *action = Some(Action::Default(None));
                    }
                    for app in openers {
                        if ui
                            .selectable_label(
                                chosen.is_some_and(|chosen| chosen.id == app.id),
                                &app.title,
                            )
                            .clicked()
                        {
                            *action = Some(Action::Default(Some(app.id.clone())));
                        }
                    }
                });
            ui.label(label("Varsayılan Craft uygulaması", 12.0, MUTE));
            if ui.add(button("Yenile")).clicked() {
                self.files = Load::Idle;
                ui.ctx().request_repaint();
            }
        });
        ui.horizontal_wrapped(|ui| {
            if let Some(parent) = self.directory.parent() {
                if ui.add(button("Üst klasör")).clicked() {
                    *action = Some(Action::Browse(parent.to_owned()));
                }
            }
            if ui.link("Proje kökü").clicked() {
                *action = Some(Action::Browse(PathBuf::new()));
            }
            let mut prefix = PathBuf::new();
            for part in self.directory.iter() {
                prefix.push(part);
                ui.label(label("/", 12.0, SOFT));
                if ui.link(part.to_string_lossy()).clicked() {
                    *action = Some(Action::Browse(prefix.clone()));
                }
            }
        });
        let rows = match &self.files {
            Load::Done(Ok(rows)) => rows,
            Load::Done(Err(error)) => {
                ui.label(label(error, 13.0, ROSE));
                return;
            }
            _ => {
                ui.spinner();
                return;
            }
        };
        if rows.is_empty() {
            ui.label(label("Bu klasör boş.", 13.0, MUTE));
            return;
        }
        let selected = self
            .selected
            .as_ref()
            .and_then(|path| rows.iter().find(|row| row.relative == *path));
        ui.horizontal(|ui| {
            ui.label(label(format!("{} öğe", rows.len()), 12.0, MUTE));
            let can_open =
                selected.is_some_and(|row| !row.blocked && (row.folder || !openers.is_empty()));
            if ui.add_enabled(can_open, button("Aç")).clicked() {
                if let Some(row) = selected {
                    *action = row_action(row, chosen, openers);
                }
            }
            if openers.is_empty() {
                ui.label(label(
                    "Açmak için bir Craft uygulaması gerekli.",
                    12.0,
                    MUTE,
                ));
            }
        });
        egui::ScrollArea::vertical()
            .id_salt(("project_files", workspace.id, root, &self.directory))
            .max_height(ui.available_height().max(120.0))
            .auto_shrink([false, false])
            .show_rows(ui, 31.0, rows.len(), |ui, range| {
                for row in &rows[range] {
                    let active = self.selected.as_ref() == Some(&row.relative);
                    let response = ui
                        .push_id(&row.relative, |ui| file_row(ui, row, active))
                        .inner;
                    if response.clicked() || response.secondary_clicked() {
                        self.selected = Some(row.relative.clone());
                    }
                    if response.double_clicked()
                        || (response.has_focus()
                            && ui.input(|input| input.key_pressed(egui::Key::Enter)))
                    {
                        *action = row_action(row, chosen, openers);
                    }
                    if !row.folder && !row.blocked {
                        response.context_menu(|ui| {
                            if ui.add_enabled(!openers.is_empty(), button("Aç")).clicked() {
                                *action = row_action(row, chosen, openers);
                                ui.close_menu();
                            }
                            ui.menu_button("Birlikte aç", |ui| {
                                if openers.is_empty() {
                                    ui.label("Craft uygulaması bulunamadı.");
                                }
                                for app in openers {
                                    if ui.button(&app.title).clicked() {
                                        *action = Some(Action::Open(
                                            row.relative.clone(),
                                            app.id.clone(),
                                        ));
                                        ui.close_menu();
                                    }
                                }
                            });
                        });
                    }
                }
            });
    }

    fn git_ui(&mut self, ui: &mut egui::Ui, workspace: &Workspace, action: &mut Option<Action>) {
        if matches!(self.git, Load::Idle) {
            let folder = workspace.folder.clone();
            let repository = workspace.github_repository.clone();
            self.git.start(ui.ctx(), move || {
                project_git::read(folder.as_deref(), repository.as_deref())
            });
        }
        self.git.poll();
        ui.horizontal_wrapped(|ui| {
            let title = if workspace.github_repository.is_some() {
                "GitHub bağlantısını düzenle"
            } else {
                "GitHub deposunu bağla"
            };
            if ui.add(button(title)).clicked() {
                *action = Some(Action::EditRepository);
            }
            if ui.add(button("Yenile")).clicked() {
                self.refresh_git();
                ui.ctx().request_repaint();
            }
        });
        let snapshot = match &self.git {
            Load::Done(Ok(snapshot)) => snapshot,
            Load::Done(Err(error)) => {
                ui.label(label(error, 13.0, ROSE));
                return;
            }
            _ => {
                ui.spinner();
                return;
            }
        };
        if !snapshot.local && snapshot.repository.is_none() {
            ui.label(label("Yerel Git deposu bulunamadı. Bir GitHub deposu bağlayarak commit geçmişini görebilirsin.", 13.0, MUTE));
            return;
        }
        egui::ScrollArea::vertical().id_salt(("project_git", workspace.id, &workspace.folder)).auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(label(format!("Dal  {}", snapshot.branch), 13.0, ACCENT).strong());
                if let Some(repo) = &snapshot.repository {
                    if ui.link(format!("{repo} ↗")).clicked() { *action = Some(Action::Visit(format!("https://github.com/{repo}"))); }
                }
            });
            if let Some((ahead, behind)) = snapshot.divergence {
                ui.label(label(format!("↑ {ahead} gönderilmemiş commit   ↓ {behind} geride   ·   {}", snapshot.upstream.as_deref().unwrap_or("")), 13.0, MINT));
                ui.label(label("Karşılaştırma yereldeki son uzak dal kaydına göre yapılır.", 11.5, MUTE));
            } else if snapshot.local {
                ui.label(label("Bu dalın karşılaştırılabilir bir uzak takip dalı yok.", 12.0, MUTE));
            } else {
                ui.label(label("Yerel değişiklikleri görmek için deponun yerel klasörünü seç.", 12.0, MUTE));
            }
            commits(ui, "Son 5 commit", &snapshot.commits, (!snapshot.local).then_some(snapshot.repository.as_deref()).flatten(), action);
            if !snapshot.unpushed.is_empty() {
                commits(ui, "Gönderilmemiş commit’ler (son 5)", &snapshot.unpushed, None, action);
            }
            if snapshot.local {
                ui.add_space(8.0);
                ui.label(label(format!("Değişen dosyalar · {}", snapshot.changes.len()), 16.0, TEXT).strong());
                if snapshot.changes.is_empty() { ui.label(label("Çalışma ağacı temiz.", 13.0, MUTE)); }
                for change in &snapshot.changes {
                    ui.horizontal(|ui| {
                        let badge = ui.add_sized([34.0, 22.0], egui::Label::new(label(&change.code, 12.0, MINT).monospace()));
                        badge.on_hover_text("İlk sütun sahnelenen, ikinci sütun çalışma ağacındaki durumu gösterir. ?? izlenmeyen dosyadır.");
                        ui.add(egui::Label::new(label(&change.path, 13.0, TEXT)).truncate()).on_hover_text(&change.path);
                    });
                }
            }
        });
    }
}

fn file_row(ui: &mut egui::Ui, row: &FileRow, active: bool) -> egui::Response {
    use egui::{pos2, vec2, Align2, FontId, Rect, Sense, StrokeKind};
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 31.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            active,
            &row.name,
        )
    });
    let fill = if active {
        egui::Color32::from_rgb(43, 34, 64)
    } else if response.hovered() {
        PANEL
    } else {
        BACK
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 5, fill);
    if response.has_focus() {
        painter.rect_stroke(rect, 5, Stroke::new(1.0_f32, ACCENT), StrokeKind::Inside);
    }
    let color = if row.blocked {
        MUTE
    } else if row.folder {
        ACCENT
    } else {
        TEXT
    };
    let center = rect.center().y;
    icon(
        painter,
        if row.folder { Icon::Folder } else { Icon::Note },
        pos2(rect.left() + 16.0, center),
        17.0,
        if row.folder { ACCENT } else { MUTE },
    );
    let clip = Rect::from_min_max(
        rect.left_top() + vec2(31.0, 0.0),
        rect.right_bottom() - vec2(100.0, 0.0),
    );
    painter.with_clip_rect(clip).text(
        pos2(clip.left(), center),
        Align2::LEFT_CENTER,
        &row.name,
        FontId::proportional(13.5),
        color,
    );
    painter.text(
        pos2(rect.right() - 12.0, center),
        Align2::RIGHT_CENTER,
        &row.detail,
        FontId::proportional(11.5),
        MUTE,
    );
    response.on_hover_text(&row.name)
}

fn row_action(row: &FileRow, chosen: Option<&Opener>, openers: &[Opener]) -> Option<Action> {
    if row.blocked {
        return None;
    }
    if row.folder {
        return Some(Action::Browse(row.relative.clone()));
    }
    let app = chosen.or_else(|| suggested(&row.relative, openers))?;
    Some(Action::Open(row.relative.clone(), app.id.clone()))
}

fn commits(
    ui: &mut egui::Ui,
    title: &str,
    commits: &[project_git::Commit],
    repo: Option<&str>,
    action: &mut Option<Action>,
) {
    ui.add_space(8.0);
    ui.label(label(title, 16.0, TEXT).strong());
    if commits.is_empty() {
        ui.label(label("Henüz commit yok.", 13.0, MUTE));
    }
    for commit in commits {
        ui.horizontal_wrapped(|ui| {
            let sha: String = commit.sha.chars().take(7).collect();
            if let Some(repo) =
                repo.filter(|_| commit.sha.bytes().all(|byte| byte.is_ascii_hexdigit()))
            {
                if ui.link(&sha).clicked() {
                    *action = Some(Action::Visit(format!(
                        "https://github.com/{repo}/commit/{}",
                        commit.sha
                    )));
                }
            } else {
                ui.label(label(sha, 12.0, ACCENT).monospace());
            }
            ui.label(label(&commit.subject, 13.0, TEXT));
            ui.label(label(
                format!("{} · {}", commit.author, commit.date),
                11.5,
                MUTE,
            ));
        });
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn suggests_translationcraft_for_json_and_craft_anything_without_it() {
        let opener = |editor: &str, title: &str| Opener { id: editor.into(), title: title.into(), editor: editor.into() };
        let both = [opener("craft-anything", "Craft Anything"), opener("translationcraft", "TranslationCraft")];
        assert_eq!(suggested(Path::new("locales/tr/common.json"), &both).map(|app| app.editor.as_str()), Some("translationcraft"));
        assert_eq!(suggested(Path::new("notes.cany"), &both).map(|app| app.editor.as_str()), Some("craft-anything"));
        assert_eq!(suggested(Path::new("tr.json"), &both[..1]).map(|app| app.editor.as_str()), Some("craft-anything"));
    }

    #[test]
    fn browses_project_contents_and_keeps_symlinks_inside_root() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        fs::create_dir_all(root.join("assets")).unwrap();
        fs::create_dir(root.join(".git")).unwrap();
        fs::write(root.join("assets/logo.svg"), "<svg/>").unwrap();
        fs::write(root.join(".env"), "").unwrap();
        fs::write(temp.path().join("outside.txt"), "outside").unwrap();
        symlink(temp.path().join("outside.txt"), root.join("outside")).unwrap();
        symlink(root.join("assets/logo.svg"), root.join("alias.svg")).unwrap();

        let rows = read_folder(&root, Path::new("")).unwrap();
        assert_eq!(
            rows.iter().map(|row| row.name.as_str()).collect::<Vec<_>>(),
            ["assets", ".env", "alias.svg", "outside"]
        );
        assert!(rows[3].blocked);
        assert_eq!(
            read_folder(&root, Path::new("assets")).unwrap()[0].name,
            "logo.svg"
        );
        assert!(confined_path(&root, Path::new("alias.svg"))
            .unwrap()
            .ends_with("assets/logo.svg"));
        assert!(confined_path(&root, Path::new("outside")).is_err());
    }
}
