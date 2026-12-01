#[cfg(target_os = "macos")]
mod ai;
mod design;
mod catalog_view;
mod craft_apps;
mod host;
mod model;
mod project_git;
mod project_view;
#[cfg(target_os = "macos")]
mod editor_window;
#[cfg(target_os = "macos")]
mod suite;
#[cfg(target_os = "macos")]
mod suite_details;
#[cfg(target_os = "macos")]
mod suite_readme;
#[cfg(target_os = "macos")]
mod suite_ui;

use design::*;
use eframe::egui::{self, Align, Color32, Context, Frame, Layout, Margin, Stroke, Vec2};
use model::{Settings, Tool, ToolKind};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    Library,
    #[cfg(target_os = "macos")]
    Ai,
    Tool,
}

enum Dialog {
    Repository { address: String },
    Web { name: String, address: String },
}

#[derive(Default, PartialEq)]
enum LibraryFilter {
    #[default]
    All,
    Enabled,
    Tabs,
    Installed,
    #[cfg(target_os = "macos")]
    Installable,
    #[cfg(target_os = "macos")]
    Updates,
}

enum LibraryItem {
    Tool(Tool),
    #[cfg(target_os = "macos")]
    Mac(&'static suite::Entry, Option<suite::Installed>),
}

struct LibraryCard {
    title: String,
    profile: catalog_view::Profile,
    enabled: bool,
    item: LibraryItem,
}

struct EmbeddedTab {
    view: host::WebView,
    #[cfg(target_os = "macos")]
    _assets: Option<craft_apps::AssetServer>,
}

impl EmbeddedTab {
    fn new(frame: &eframe::Frame, tool: &Tool, workspace: &model::Workspace) -> Result<Self, String> {
        #[cfg(target_os = "macos")]
        let mut assets = None;
        let (location, local, project) = match &tool.kind {
            ToolKind::Web(url) => (url.clone(), false, None),
            ToolKind::Html(path) => (path.to_string_lossy().into_owned(), true, None),
            #[cfg(target_os = "macos")]
            ToolKind::Craft(id) => {
                let (app, root) = craft_apps::installed().into_iter().find(|(app, _)| app.id == *id)
                    .ok_or("Editörün web dosyaları bulunamadı.")?;
                let port = match app.id.as_str() {
                    "wordcraft" => 48371,
                    "vectorcraft" => 48372,
                    "soundcraft" => 48373,
                    "craft-anything" => 48374,
                    "effectcraft" => 48375,
                    id => craft_apps::local_editor(id).map_or(0, |editor| editor.port),
                };
                let fonts = craft_apps::serves_system_fonts(&app.id);
                let server = craft_apps::AssetServer::start(&root, port, fonts)
                    .or_else(|err| if port == 0 { Err(err) } else { craft_apps::AssetServer::start(&root, 0, fonts) })
                    .map_err(|err| format!("{} başlatılamadı. {err}", tool.title))?;
                let location = server.url();
                assets = Some(server);
                (location, false, Some(workspace.id))
            }
            _ => return Err("Bu araç için bir sekme görünümü bulunamadı.".into()),
        };
        let view = host::WebView::new(frame, &location, local, project)
            .ok_or("Sekme görünümü başlatılamadı.")?;
        view.set_folder(workspace.folder.as_deref());
        Ok(Self {
            view,
            #[cfg(target_os = "macos")]
            _assets: assets,
        })
    }
}

struct Studio {
    path: PathBuf,
    state: Settings,
    tools: Vec<Tool>,
    page: Page,
    query: String,
    library_filter: LibraryFilter,
    library_category: Option<&'static str>,
    dialog: Option<Dialog>,
    dialog_error: Option<String>,
    notice: Option<String>,
    folder_picker: Option<mpsc::Receiver<Option<PathBuf>>>,
    dirty: bool,
    can_save: bool,
    #[cfg(target_os = "macos")]
    suite: suite_ui::Suite,
    capture: Option<PathBuf>,
    captured: bool,
    frame: u16,
    focused: bool,
    project: project_view::ProjectView,
    #[cfg(target_os = "macos")]
    ai: ai::Panel,
    embedded: HashMap<String, EmbeddedTab>,
    visible_tab: Option<String>,
    #[cfg(target_os = "macos")]
    pending_document: Option<(String, PathBuf)>,
    /// An unsaved-changes sheet that is up, and what it is about.
    closing: Option<(CloseTarget, mpsc::Receiver<host::CloseChoice>)>,
    /// Set once the person chose to close without saving.
    allow_quit: bool,
}

/// What an unsaved-changes sheet decides about: quitting, or closing one tab.
enum CloseTarget {
    Window { tab: String },
    Tab { id: String, disable: bool, tab: String },
}

impl Studio {
    fn new(ctx: &Context, capture: Option<PathBuf>) -> Self {
        configure(ctx);
        let path = model::state_path();
        let result = if capture.is_some() { Ok(Settings::default()) } else { Settings::read(&path) };
        let can_save = result.is_ok() && capture.is_none();
        let (mut state, notice) = match result {
            Ok(state) => (state, None),
            Err(err) => (Settings::default(), Some(format!("Kayıt okunamadı. Bu oturum geçici. {err}"))),
        };
        let tools = model::discover(&state.tools);
        let workspace = state.workspace_mut();
        workspace.tabs.retain(|id| tools.iter().any(|tool| tool.id == *id && tool.is_embeddable()));
        if workspace.selected.as_ref().is_some_and(|id| !workspace.tabs.contains(id)) {
            workspace.selected = workspace.tabs.last().cloned();
        }
        let page = Page::Home;
        Self { path, state, tools, page, query: String::new(), library_filter: LibraryFilter::All, library_category: None, dialog: None, dialog_error: None, notice, folder_picker: None,
            dirty: false, can_save,
            #[cfg(target_os = "macos")]
            suite: suite_ui::Suite::default(),
            capture, captured: false, frame: 0, focused: false, project: project_view::ProjectView::default(),
            embedded: HashMap::new(), visible_tab: None,
            #[cfg(target_os = "macos")]
            ai: ai::Panel::default(),
            #[cfg(target_os = "macos")]
            pending_document: None, closing: None, allow_quit: false }
    }

    fn save(&mut self) {
        if self.dirty && self.can_save {
            if let Err(err) = self.state.save(&self.path) {
                self.notice = Some(format!("Stüdyo kaydedilemedi. {err}"));
            }
        }
        self.dirty = false;
    }

    fn record(&mut self, result: Result<(), String>, success: &str) {
        self.notice = match result {
            Ok(()) if success.is_empty() => None,
            Ok(()) => Some(success.into()),
            Err(error) => Some(error),
        };
    }

    fn add_tool(&mut self, tool: Tool) {
        if !self.state.tools.iter().any(|item| item.id == tool.id) {
            self.state.tools.push(tool.clone());
            self.tools = model::discover(&self.state.tools);
            #[cfg(target_os = "macos")]
            self.suite.scan(&self.state.tools);
        }
        self.enable_tool(&tool.id);
        self.open_tool(&tool.id);
    }

    fn open_tool(&mut self, id: &str) {
        let Some(tool) = self.tools.iter().find(|tool| tool.id == id).cloned() else {
            self.notice = Some("Bu araç bulunamadı.".into());
            return;
        };
        self.open_tool_document(&tool, None);
    }

    #[cfg(target_os = "macos")]
    fn bundled_tool(&self, editor: &str) -> Option<&Tool> {
        self.tools.iter().find(|tool| matches!(&tool.kind, ToolKind::Craft(id) if id == editor))
    }

    fn tab_id(&self, tool: &Tool) -> Option<String> {
        if tool.is_embeddable() {
            return Some(tool.id.clone());
        }
        #[cfg(target_os = "macos")]
        if matches!(&tool.kind, ToolKind::MacApp(_)) {
            let editor = match craft_apps::local_editor_titled(&tool.title) {
                Some(editor) => editor.id,
                None => suite::library_entry(tool)?.id.as_str(),
            };
            return self.bundled_tool(editor).map(|tool| tool.id.clone());
        }
        None
    }

    fn open_location(&self, tool: &Tool) -> &'static str {
        if self.tab_id(tool).is_some() { "Sekmede" } else { "Ayrı pencere" }
    }

    fn open_tool_document(&mut self, tool: &Tool, document: Option<&Path>) {
        if let Some(id) = self.tab_id(tool) {
            self.enable_tool(&tool.id);
            self.select_tab(&id);
            #[cfg(target_os = "macos")]
            if let Some(path) = document {
                self.pending_document = Some((id, path.to_owned()));
            }
            return;
        }
        #[cfg(target_os = "macos")]
        if let ToolKind::MacApp(path) = &tool.kind {
            let result = host::launch_app(path, self.state.workspace().folder.as_deref(), document);
            self.record(result, "");
            return;
        }
        self.notice = Some("Bu araç bu platformda açılamıyor.".into());
    }

    #[cfg(target_os = "macos")]
    fn open_suite_copy(&mut self, editor: &str, path: &Path) {
        if let Some(id) = self.bundled_tool(editor).map(|tool| tool.id.clone()) {
            self.select_tab(&id);
        } else {
            let result = host::launch_app(path, self.state.workspace().folder.as_deref(), None);
            self.record(result, "");
        }
    }

    #[cfg(target_os = "macos")]
    fn installed_editor(&self, id: &str) -> Option<&Path> {
        if id == "craft-anything" {
            return None;
        }
        self.tools.iter().find_map(|tool| match &tool.kind {
            ToolKind::MacApp(path) if path.is_dir() && (
                craft_apps::local_editor_titled(&tool.title).is_some_and(|editor| editor.id == id)
                || suite::library_entry(tool).is_some_and(|entry| entry.id == id)
            ) => Some(path.as_path()),
            _ => None,
        })
    }

    fn enable_tool(&mut self, id: &str) {
        let enabled = &mut self.state.workspace_mut().enabled;
        if !enabled.iter().any(|active| active == id) {
            enabled.push(id.to_owned());
            self.dirty = true;
        }
    }

    fn select_tab(&mut self, id: &str) {
        self.state.workspace_mut().open(id);
        self.page = Page::Tool;
        self.notice = None;
        self.dirty = true;
    }

    /// Closes a tab, first asking when its page has unsaved changes.
    fn close_tab(&mut self, id: &str, disable: bool) {
        let tab = self.tools.iter().find(|tool| tool.id == id)
            .and_then(|tool| self.tab_id(tool)).unwrap_or_else(|| id.to_owned());
        if self.closing.is_none() {
            if let Some(embedded) = self.embedded.get(&tab).filter(|embedded| embedded.view.dirty()) {
                let title = self.tools.iter().find(|tool| tool.id == tab).map_or(tab.clone(), |tool| tool.title.clone());
                let (sender, receiver) = mpsc::channel();
                if embedded.view.confirm_close(&title, 1, move |choice| { let _ = sender.send(choice); }) {
                    self.closing = Some((CloseTarget::Tab { id: id.to_owned(), disable, tab }, receiver));
                }
                return;
            }
        }
        self.close_tab_now(id, disable);
    }

    fn close_tab_now(&mut self, id: &str, disable: bool) {
        let tab = self.tools.iter().find(|tool| tool.id == id)
            .and_then(|tool| self.tab_id(tool)).unwrap_or_else(|| id.to_owned());
        self.embedded.remove(&tab);
        #[cfg(target_os = "macos")]
        if self.pending_document.as_ref().is_some_and(|(target, _)| target == &tab) {
            self.pending_document = None;
        }
        self.state.workspace_mut().close(&tab);
        if disable {
            self.state.workspace_mut().disable(id);
        }
        if self.page == Page::Tool && self.state.workspace().selected.is_none() {
            self.page = Page::Home;
        }
        self.dirty = true;
    }

    fn repository_dialog(&mut self) {
        self.dialog_error = None;
        let address = self.state.workspace().github_repository.as_ref()
            .map(|repo| format!("https://github.com/{repo}")).unwrap_or_default();
        self.dialog = Some(Dialog::Repository { address });
    }

    fn sidebar(&mut self, ctx: &Context, frame: &eframe::Frame) {
        let compact = self.state.sidebar_collapsed;
        let width = if compact { 64.0 } else { 232.0 };
        let margin = if compact { 12 } else { 16 };
        egui::SidePanel::left("studiocraft_sidebar").exact_width(width).resizable(false)
            .frame(Frame::new().fill(SIDE).stroke(Stroke::new(1.0_f32, LINE)).inner_margin(Margin::same(margin)))
            .show(ctx, |ui| {
                let toggle_title = if compact { "Kenar çubuğunu genişlet" } else { "Kenar çubuğunu daralt" };
                ui.horizontal(|ui| {
                    if !compact {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(34.0), egui::Sense::hover());
                        ui.painter().rect_filled(rect, 9, ACCENT);
                        icon(ui.painter(), Icon::Brand, rect.center(), 25.0, Color32::from_rgb(37, 23, 73));
                        ui.label(label("StudioCraft", 20.0, TEXT).strong());
                    }
                    let alignment = if compact { Align::Center } else { Align::Max };
                    ui.with_layout(Layout::top_down(alignment), |ui| {
                        let kind = if compact { Icon::SidebarExpand } else { Icon::SidebarCollapse };
                        if icon_button(ui, toggle_title, kind, 34.0, false).on_hover_text(toggle_title).clicked() {
                            self.state.sidebar_collapsed = !compact;
                            self.dirty = true;
                            ctx.request_repaint();
                        }
                    });
                });
                ui.add_space(23.0);

                if nav(ui, "Stüdyo görünümü", Icon::Home, self.page == Page::Home, compact).clicked() {
                    self.show_project();
                }
                if nav(ui, "Uygulama kütüphanesi", Icon::Grid, self.page == Page::Library, compact).clicked() {
                    self.open_library(ctx);
                }
                #[cfg(target_os = "macos")]
                if nav(ui, "AI çalışma alanı", Icon::Spark, self.page == Page::Ai, compact).clicked() {
                    self.page = Page::Ai;
                }
                ui.add_space(17.0);
                ui.separator();
                ui.add_space(12.0);
                if !compact { ui.label(label("ETKİN ARAÇLAR", 10.5, MUTE).strong()); }
                let ids = self.state.workspace().enabled.clone();
                egui::ScrollArea::vertical().id_salt("enabled_tools").max_height((ui.available_height() - 89.0).max(55.0)).show(ui, |ui| {
                    if ids.is_empty() && !compact {
                        ui.label(label("Henüz araç eklenmedi.", 12.0, SOFT));
                    }
                    for id in ids {
                        let Some(tool) = self.tools.iter().find(|tool| tool.id == id).cloned() else {
                            if compact {
                                nav(ui, "Araç bulunamadı", Icon::App, false, true).context_menu(|ui| {
                                    if ui.button("Stüdyodan kaldır").clicked() {
                                        self.close_tab(&id, true);
                                        ui.close_menu();
                                    }
                                });
                            } else {
                                ui.horizontal(|ui| {
                                    ui.label(label("Araç bulunamadı", 12.0, MUTE));
                                    if ui.small_button("Kaldır").clicked() { self.close_tab(&id, true); }
                                });
                            }
                            continue;
                        };
                        let active = self.page == Page::Tool
                            && self.tab_id(&tool).is_some_and(|tab| self.state.workspace().selected.as_deref() == Some(tab.as_str()));
                        let response = nav(ui, &tool.title, catalog_view::tool_profile(&tool).icon, active, compact)
                            .on_hover_text(self.open_location(&tool));
                        if response.clicked() {
                            self.open_tool(&id);
                        }
                        response.context_menu(|ui| {
                            if ui.button("Stüdyodan kaldır").clicked() {
                                self.close_tab(&id, true);
                                ui.close_menu();
                            }
                        });
                    }
                });

                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    let title = "Proje klasörü seç";
                    let response = if compact {
                        icon_button(ui, title, Icon::Folder, ui.available_width(), true)
                    } else {
                        ui.add_sized([ui.available_width(), 34.0], primary(title))
                    };
                    let hint = self.state.workspace().folder.as_ref().map(|path| format!("{title}\n{}", path.display()))
                        .unwrap_or_else(|| title.into());
                    let response = response.on_hover_text(hint);
                    if response.clicked() {
                        self.pick_project_folder(ctx, frame);
                    }
                    ui.separator();
                });
            });
    }

    fn header(&mut self, ctx: &Context) {
        egui::TopBottomPanel::top("studiocraft_header")
            .frame(Frame::new().fill(BACK).inner_margin(Margin::symmetric(26, 12)).stroke(Stroke::new(1.0_f32, LINE)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let root = self.state.workspace().folder.as_deref();
                    let title = root.map(|path| path.file_name().unwrap_or(path.as_os_str()).to_string_lossy());
                    ui.label(label(if root.is_some() { "Proje" } else { "StudioCraft" }, 13.0, MUTE));
                    if let Some(title) = title {
                        ui.label(label("/", 13.0, SOFT));
                        ui.add(egui::Label::new(label(title, 14.0, TEXT).strong()).truncate());
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(primary("+ Araç ekle")).clicked() { self.open_library(ctx); }
                    });
                });
            });

        let ids = self.state.workspace().tabs.clone();
        if ids.is_empty() { return; }
        egui::TopBottomPanel::top("tool_tabs")
            .frame(Frame::new().fill(SIDE).inner_margin(Margin::symmetric(13, 5)).stroke(Stroke::new(1.0_f32, LINE)))
            .show(ctx, |ui| {
                egui::ScrollArea::horizontal().auto_shrink([false, true]).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for id in ids {
                            let tool = self.tools.iter().find(|tool| tool.id == id);
                            let title = tool.map(|tool| tool.title.clone()).unwrap_or_else(|| "Araç bulunamadı".into());
                            let active = self.page == Page::Tool && self.state.workspace().selected.as_deref() == Some(id.as_str());
                            let fill = if active { Color32::from_rgb(45, 35, 67) } else { PANEL };
                            Frame::new().fill(fill).corner_radius(6).inner_margin(Margin::symmetric(4, 0)).show(ui, |ui| {
                                if ui.add(egui::Button::new(label(title, 13.0, if active { ACCENT } else { TEXT })).frame(false)).clicked() {
                                    self.select_tab(&id);
                                }
                                if ui.add(egui::Button::new(label("×", 14.0, MUTE)).frame(false)).on_hover_text("Sekmeyi kapat").clicked() {
                                    self.close_tab(&id, false);
                                }
                            });
                        }
                    });
                });
            });
    }

    fn open_library(&mut self, _ctx: &Context) {
        if self.page != Page::Library {
            self.page = Page::Library;
            #[cfg(target_os = "macos")]
            self.load_suite_catalog(_ctx);
        }
    }

    fn library_cards(&self) -> Vec<LibraryCard> {
        let active = &self.state.workspace().enabled;
        let mut cards: Vec<_> = self.tools.iter().filter_map(|tool| {
            #[cfg(target_os = "macos")]
            if matches!(&tool.kind, ToolKind::MacApp(path) if self.suite.manages_copy(path)) {
                return None;
            }
            #[cfg(target_os = "macos")]
            if matches!(&tool.kind, ToolKind::Craft(id) if self.installed_editor(id).is_some()) {
                return None;
            }
            Some(LibraryCard {
                title: tool.title.clone(),
                profile: catalog_view::tool_profile(tool),
                enabled: active.contains(&tool.id),
                item: LibraryItem::Tool(tool.clone()),
            })
        }).collect();

        #[cfg(target_os = "macos")]
        for entry in suite::entries() {
            let copies = self.suite.copies(entry);
            let instances = copies.iter().map(Some).chain(copies.is_empty().then_some(None));
            for copy in instances {
                let profile = catalog_view::craft_profile(&entry.id).unwrap_or_else(|| {
                    catalog_view::profile("Craft uygulaması", "Craft macOS uygulaması.", Icon::App, VIOLET)
                });
                let enabled = copy.is_some_and(|app| active.contains(&Tool::mac_id(&app.path)));
                cards.push(LibraryCard {
                    title: entry.title.clone(), profile, enabled, item: LibraryItem::Mac(entry, copy.cloned()),
                });
            }
        }
        cards.sort_by_key(|card| {
            let rank = match &card.item {
                _ if card.enabled => 0,
                #[cfg(target_os = "macos")]
                LibraryItem::Mac(_, None) => 2,
                _ => 1,
            };
            (rank, card.title.to_lowercase())
        });
        cards
    }

    fn library(&mut self, ui: &mut egui::Ui, _ctx: &Context) {
        let cards = self.library_cards();
        let categories = cards.iter().map(|card| card.profile.category).collect::<std::collections::BTreeSet<_>>();
        let stats = [
            ("uygulama", cards.len().to_string()),
            ("etkin araç", cards.iter().filter(|card| card.enabled).count().to_string()),
        ];
        catalog_view::header(
            ui, "Uygulama kütüphanesi", "Craft uygulamalarını kur, güncelle ve stüdyo araçlarını yönet.", ACCENT, &stats,
        );
        ui.add_space(5.0);
        catalog_view::toolbar(ui, |ui| {
            ui.add(egui::TextEdit::singleline(&mut self.query)
                .hint_text("Uygulama veya kategori ara").desired_width(185.0));
            for (filter, title) in [
                (LibraryFilter::All, "Tümü"),
                (LibraryFilter::Enabled, "Stüdyoda"),
                (LibraryFilter::Tabs, "Sekmede"),
                (LibraryFilter::Installed, "Kurulu Mac"),
                #[cfg(target_os = "macos")]
                (LibraryFilter::Installable, "Kurulabilir"),
                #[cfg(target_os = "macos")]
                (LibraryFilter::Updates, "Güncellemeler"),
            ] {
                ui.selectable_value(&mut self.library_filter, filter, title);
            }
            egui::ComboBox::from_id_salt("library_category")
                .selected_text(self.library_category.unwrap_or("Kategoriler"))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.library_category, None, "Tüm kategoriler");
                    for category in categories {
                        ui.selectable_value(&mut self.library_category, Some(category), category);
                    }
                });
        });
        ui.horizontal_wrapped(|ui| {
            #[cfg(target_os = "macos")]
            self.suite_refresh_button(ui, _ctx);
            #[cfg(not(target_os = "macos"))]
            if ui.add(button("Yenile")).clicked() {
                self.tools = model::discover(&self.state.tools);
            }
            if ui.add(button("+ Web adresi")).clicked() {
                self.dialog_error = None;
                self.dialog = Some(Dialog::Web { name: String::new(), address: String::new() });
            }
            #[cfg(target_os = "macos")]
            ui.menu_button(label("+ Bu Mac’ten ekle", 13.0, TEXT), |ui| {
                if ui.button("Mac uygulaması seç").clicked() {
                    ui.close_menu();
                    if let Some(path) = host::pick(0, None) {
                        if let Some(tool) = model::mac_tool(path) { self.add_tool(tool); }
                    }
                }
                if ui.button("Yerel HTML seç").clicked() {
                    ui.close_menu();
                    if let Some(path) = host::pick(1, self.state.workspace().folder.as_deref()) {
                        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                        self.add_tool(Tool::new(name, ToolKind::Html(path)));
                    }
                }
            });
        });
        #[cfg(target_os = "macos")]
        self.suite_status(ui);
        ui.add_space(4.0);
        let query = self.query.trim().to_lowercase();
        let visible: Vec<_> = cards.iter().filter(|card| {
            let allowed = match self.library_filter {
                LibraryFilter::All => true,
                LibraryFilter::Enabled => card.enabled,
                LibraryFilter::Tabs => match &card.item {
                    LibraryItem::Tool(tool) => self.tab_id(tool).is_some(),
                    #[cfg(target_os = "macos")]
                    LibraryItem::Mac(entry, _) => self.bundled_tool(&entry.id).is_some(),
                },
                LibraryFilter::Installed => match &card.item {
                    LibraryItem::Tool(tool) => matches!(tool.kind, ToolKind::MacApp(_)),
                    #[cfg(target_os = "macos")]
                    LibraryItem::Mac(_, copy) => copy.is_some(),
                },
                #[cfg(target_os = "macos")]
                LibraryFilter::Installable => matches!(&card.item, LibraryItem::Mac(entry, None) if self.suite.has_release(entry)),
                #[cfg(target_os = "macos")]
                LibraryFilter::Updates => matches!(&card.item, LibraryItem::Mac(entry, Some(copy)) if self.suite.can_update(entry, copy)),
            };
            allowed
                && self.library_category.is_none_or(|category| category == card.profile.category)
                && (query.is_empty() || [card.title.as_str(), card.profile.category, card.profile.description]
                    .iter().any(|value| value.to_lowercase().contains(&query)))
        }).collect();

        if visible.is_empty() {
            #[cfg(target_os = "macos")]
            let checking = self.suite.catalog_pending()
                && matches!(self.library_filter, LibraryFilter::Updates | LibraryFilter::Installable);
            #[cfg(not(target_os = "macos"))]
            let checking = false;
            if !checking {
                ui.label(label("Bu filtreyle eşleşen bir uygulama bulunamadı.", 13.0, MUTE));
            }
        }
        catalog_view::grid(ui, &visible, |ui, card| {
            match &card.item {
                LibraryItem::Tool(tool) => ui.push_id(&tool.id, |ui| {
                    let location = self.open_location(tool);
                    catalog_view::card(ui, &card.title, &card.profile, |ui| {
                        catalog_view::chip(ui, location, catalog_view::BLUE);
                        if card.enabled { catalog_view::chip(ui, "Stüdyoda", MINT); }
                    }, |ui| {
                        if ui.add(primary(if card.enabled { "Aç" } else { "Etkinleştir ve aç" })).clicked() {
                            self.enable_tool(&tool.id);
                            self.open_tool(&tool.id);
                        }
                        if card.enabled && ui.add(button("Devre dışı bırak")).clicked() {
                            self.close_tab(&tool.id, true);
                        }
                        #[cfg(target_os = "macos")]
                        if ui.add(button("Ayrıntılar")).clicked() {
                            self.open_library_details(_ctx, tool.clone());
                        }
                    });
                }).inner,
                #[cfg(target_os = "macos")]
                LibraryItem::Mac(entry, copy) => ui.push_id((&entry.id, copy.as_ref().map(|app| &app.path)), |ui| {
                    self.suite_card(ui, _ctx, entry, copy.as_ref(), &card.profile);
                }).inner,
            }
        });
    }

    fn pick_project_folder(&mut self, ctx: &Context, frame: &eframe::Frame) {
        if self.folder_picker.is_some() { return; }
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        let initial = self.state.workspace().folder.as_deref();
        if host::pick_folder(frame, initial, move |folder| {
            let _ = sender.send(folder);
            ctx.request_repaint();
        }) {
            self.folder_picker = Some(receiver);
        } else {
            self.notice = Some("Proje klasörü seçim penceresi açılamadı.".into());
        }
    }

    fn finish_folder_selection(&mut self) {
        let Some(receiver) = &self.folder_picker else { return; };
        let selected = match receiver.try_recv() {
            Ok(selected) => selected,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => None,
        };
        self.folder_picker = None;
        let Some(path) = selected else { return; };
        if self.state.workspace_mut().select_folder(path) {
            self.project = project_view::ProjectView::default();
            #[cfg(target_os = "macos")]
            {
                self.pending_document = None;
                self.ai.reset_project_context();
            }
            for tab in self.embedded.values() {
                tab.view.set_folder(self.state.workspace().folder.as_deref());
            }
            self.dirty = true;
        }
        self.show_project();
        self.notice = None;
    }

    fn export_notes(&mut self, folder: &Path, workspace: u64, notes: &str) {
        let file = folder.join(format!("StudioCraft-notlar-{workspace}.txt"));
        let result = std::fs::write(file, notes).map_err(|error| error.to_string());
        self.record(result, "Notlar proje klasörüne kaydedildi.");
    }

    fn selected_tool(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let selected = self.state.workspace().selected.as_deref();
        if selected == Some(model::NOTES) {
            egui::ScrollArea::vertical().show(ui, |ui| self.notes(ui));
            return;
        }
        let Some(tool) = self.tools.iter().find(|tool| Some(tool.id.as_str()) == selected) else {
            ui.label(label("Bu sekmenin aracı bulunamadı.", 14.0, MUTE));
            return;
        };
        let id = tool.id.clone();
        if !self.embedded.contains_key(&id) {
            match EmbeddedTab::new(frame, tool, self.state.workspace()) {
                Ok(tab) => { self.embedded.insert(id.clone(), tab); }
                Err(error) => {
                    ui.label(label(error, 14.0, ROSE));
                    if ui.add(button("Yeniden dene")).clicked() { ui.ctx().request_repaint(); }
                    return;
                }
            }
        }
        let view = &self.embedded[&id].view;
        ui.horizontal(|ui| {
            if matches!(tool.kind, ToolKind::Web(_) | ToolKind::Html(_)) {
                if ui.add(button("Geri")).clicked() { view.action(0); }
                if ui.add(button("İleri")).clicked() { view.action(2); }
            }
            if ui.add(button("Yenile")).clicked() { view.action(1); }
        });
        #[cfg(target_os = "macos")]
        if self.pending_document.as_ref().is_some_and(|(target, _)| target == &id) {
            if let Some((_, path)) = self.pending_document.take() {
                if let Err(error) = view.open_document(&path, path.file_name().unwrap_or_default()) {
                    self.notice = Some(error);
                }
            }
        }
        if let Some(error) = view.error() {
            ui.label(label(error, 13.0, ROSE));
        }
        let rect = ui.available_rect_before_wrap();
        if self.dialog.is_none() && self.folder_picker.is_none() && rect.is_positive() {
            view.place(Some(rect), ui.ctx().zoom_factor());
            self.visible_tab = Some(id);
        }
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }

    fn notes(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(label("Stüdyo notları", 25.0, TEXT).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let workspace = self.state.workspace();
                let folder = workspace.folder.as_ref().filter(|path| path.is_dir());
                let response = ui.add_enabled(folder.is_some(), button("Proje klasörüne çıkar"));
                if folder.is_none() {
                    response.on_disabled_hover_text("Önce kenar çubuğundan bir proje klasörü seç.");
                } else if response.clicked() {
                    if let Some(folder) = folder {
                        self.export_notes(&folder.to_path_buf(), workspace.id, &workspace.notes.clone());
                    }
                }
            });
        });
        ui.label(label("Bu stüdyoya ait notlar otomatik kaydedilir.", 13.0, MUTE));
        ui.add_space(10.0);
        let workspace = self.state.workspace_mut();
        let editor = egui::TextEdit::multiline(&mut workspace.notes).id_salt(workspace.id)
            .font(egui::TextStyle::Monospace).desired_width(f32::INFINITY).desired_rows(16)
            .hint_text("Bir not yaz…");
        self.dirty |= ui.add(editor).changed();
    }

    fn dialog(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.dialog.take() else { return; };
        let title = match dialog {
            Dialog::Repository { .. } => "GitHub deposunu bağla",
            Dialog::Web { .. } => "Web uygulaması ekle",
        };
        let mut submit = false;
        let mut cancel = false;
        egui::Window::new(title).collapsible(false).resizable(false).fixed_size([390.0, 145.0])
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_min_width(365.0);
                match &mut dialog {
                    Dialog::Repository { address } => {
                        ui.label("GitHub depo adresi");
                        ui.add(egui::TextEdit::singleline(address).desired_width(f32::INFINITY).char_limit(300)
                            .hint_text("https://github.com/sahip/depo"));
                        ui.label(label("Git adresini otomatik algılamak için alanı boş bırak.", 12.0, MUTE));
                    }
                    Dialog::Web { name, address } => {
                        ui.label("Uygulama adı");
                        ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY).char_limit(60));
                        ui.label("Web adresi");
                        ui.add(egui::TextEdit::singleline(address).desired_width(f32::INFINITY).hint_text("https://"));
                    }
                }
                if let Some(error) = &self.dialog_error { ui.label(label(error.clone(), 12.5, ROSE)); }
                ui.add_space(5.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    submit = ui.add(primary("Kaydet")).clicked();
                    cancel = ui.add(button("Vazgeç")).clicked();
                });
            });
        if cancel || ctx.input(|input| input.key_pressed(egui::Key::Escape)) { return; }
        if !submit {
            self.dialog = Some(dialog);
            return;
        }
        let result = match &dialog {
            Dialog::Repository { address } => {
                let repository = project_git::github_repository(address);
                if !address.trim().is_empty() && repository.is_none() {
                    Err("Bir GitHub depo adresi gir. Örnek https://github.com/sahip/depo")
                } else {
                    self.state.workspace_mut().github_repository = repository;
                    self.project.refresh_git();
                    self.dirty = true;
                    Ok(())
                }
            }
            Dialog::Web { name, address } => {
                if name.trim().is_empty() {
                    Err("Bir uygulama adı gir.")
                } else {
                    model::web_url(address).map(|url| self.add_tool(Tool::new(name.trim().into(), ToolKind::Web(url))))
                }
            }
        };
        if let Err(error) = result {
            self.dialog_error = Some(error.into());
            self.dialog = Some(dialog);
        }
    }

    #[cfg(target_os = "macos")]
    fn ai_page(&mut self, ui: &mut egui::Ui) {
        let root = self.state.workspace().folder.clone();
        let Some(event) = self.ai.ui(ui, root.as_deref()) else { return; };
        let result = match event {
            ai::Event::InsertToolNames => {
                let names = self.tools.iter().take(60).map(|tool| tool.title.as_str()).collect::<Vec<_>>();
                self.ai.append_context(&format!("StudioCraft araçları: {}", names.join(", ")));
                Ok("Araç adları isteme eklendi.".into())
            }
            ai::Event::Apply(action) => self.apply_ai_action(action, root.as_deref()),
            ai::Event::OpenAsset(path) => {
                let trusted_path = root.as_deref().and_then(|root| {
                    let root = root.canonicalize().ok()?;
                    let relative = path.strip_prefix(&root).ok()?;
                    project_view::confined_path(&root, relative).ok().filter(|path| path.is_file())
                });
                trusted_path.ok_or("Üretim dosyası proje klasöründe bulunamadı.".to_owned())
                    .and_then(host::show).map(|_| "Çıktı açıldı.".to_owned())
            }
        };
        self.ai.feedback(result);
    }

    #[cfg(target_os = "macos")]
    fn apply_ai_action(&mut self, action: ai::StudioAction, root: Option<&Path>) -> Result<String, String> {
        match action {
            ai::StudioAction::ListProjectFiles => {
                let root = root.ok_or("Önce bir proje klasörü seç.")?;
                let mut files = std::fs::read_dir(root).map_err(|err| err.to_string())?
                    .filter_map(Result::ok)
                    .filter_map(|entry| {
                        let name = entry.file_name().into_string().ok()?;
                        (!name.starts_with('.')).then_some(name)
                    }).take(101).collect::<Vec<_>>();
                files.sort();
                let truncated = files.len() > 100;
                files.truncate(100);
                if files.is_empty() { return Ok("Proje kökünde görünür dosya yok.".into()); }
                if truncated { files.push("…".to_owned()); }
                Ok(files.join("
"))
            }
            ai::StudioAction::OpenTool { app } => {
                let tool = self.ai_tool(&app)?;
                self.open_tool_document(&tool, None);
                self.notice.take().map_or_else(|| Ok(format!("{} açıldı.", tool.title)), Err)
            }
            ai::StudioAction::OpenProjectFile { path, app } => {
                let root = root.ok_or("Önce bir proje klasörü seç.")?;
                let relative = Path::new(&path);
                if !relative.components().all(|component| {
                    matches!(component, std::path::Component::Normal(part) if !part.to_string_lossy().starts_with('.'))
                }) {
                    return Err("Proje köküne göre görünür bir dosya yolu kullan.".into());
                }
                let file = project_view::confined_path(root, relative)
                    .map_err(|_| "Dosya proje klasörü içinde bulunamadı.")?;
                if !file.is_file() { return Err("Seçilen yol normal bir dosya değil.".into()); }
                let tool = self.ai_tool(&app)?;
                if !matches!(tool.kind, ToolKind::Craft(_) | ToolKind::MacApp(_)) {
                    return Err("Proje dosyası için bir Craft editörü veya Mac uygulaması seç.".into());
                }
                self.open_tool_document(&tool, Some(&file));
                self.notice.take().map_or_else(|| Ok(format!("Dosya {} uygulamasına gönderildi.", tool.title)), Err)
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn ai_tool(&self, name: &str) -> Result<Tool, String> {
        let mut tools = self.tools.iter().filter(|tool| tool.title.eq_ignore_ascii_case(name.trim()));
        let tool = tools.next().ok_or("AI’ın önerdiği uygulama kütüphanede bulunamadı.")?;
        if tools.next().is_some() {
            return Err("Bu adla birden fazla araç var. Uygulamayı kütüphaneden seç.".into());
        }
        Ok(tool.clone())
    }

    fn screen_capture(&mut self, ctx: &Context) {
        let Some(path) = &self.capture else { return; };
        ctx.request_repaint_after(Duration::from_millis(12));
        if self.captured { return; }
        #[cfg(target_os = "macos")]
        if self.page == Page::Library && self.suite.catalog_pending() { return; }
        self.frame = self.frame.saturating_add(1);
        if matches!(self.frame, 120 | 180 | 240) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        let screenshot = ctx.input(|input| input.events.iter().find_map(|event| {
            if let egui::Event::Screenshot { image, .. } = event { Some(image.clone()) } else { None }
        }));
        if self.frame >= 360 && screenshot.is_none() {
            eprintln!("Pencereden ekran görüntüsü alınamadı.");
            std::process::exit(1);
        }
        if let Some(image) = screenshot {
            let rgba: Vec<u8> = image.pixels.iter().flat_map(|pixel| pixel.to_array()).collect();
            let result = (|| {
                if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                    std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
                }
                image::save_buffer_with_format(path, &rgba, image.size[0] as u32, image.size[1] as u32,
                    image::ColorType::Rgba8, image::ImageFormat::Png).map_err(|error| error.to_string())
            })();
            if let Err(err) = result {
                eprintln!("Ekran görüntüsü kaydedilemedi. {err}");
                std::process::exit(1);
            }
            self.captured = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl Studio {
    /// Quitting or closing a tab with unsaved changes asks first: save, close without saving, or cancel.
    fn guard_unsaved(&mut self, ctx: &Context) {
        if let Some((_, receiver)) = &self.closing {
            match receiver.try_recv() {
                Ok(choice) => {
                    let (target, _) = self.closing.take().unwrap();
                    match (choice, target) {
                        (host::CloseChoice::Discard, CloseTarget::Window { .. }) => {
                            self.allow_quit = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        (host::CloseChoice::Discard, CloseTarget::Tab { id, disable, .. }) => self.close_tab_now(&id, disable),
                        (host::CloseChoice::Save, CloseTarget::Window { tab } | CloseTarget::Tab { tab, .. }) => {
                            if let Some(embedded) = self.embedded.get(&tab) { embedded.view.request_save(); }
                        }
                        (host::CloseChoice::Cancel, _) => {}
                    }
                }
                Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
                Err(mpsc::TryRecvError::Disconnected) => self.closing = None,
            }
        }
        if !ctx.input(|input| input.viewport().close_requested()) || self.allow_quit {
            return;
        }
        let dirty: Vec<String> = self.embedded.iter().filter(|(_, tab)| tab.view.dirty()).map(|(id, _)| id.clone()).collect();
        let Some(first) = dirty.first().cloned() else { return };
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        if self.closing.is_some() {
            return;
        }
        // Show the tab the question is about.
        self.select_tab(&first);
        let title = self.tools.iter().find(|tool| tool.id == first).map_or(first.clone(), |tool| tool.title.clone());
        let (sender, receiver) = mpsc::channel();
        if self.embedded[&first].view.confirm_close(&title, dirty.len(), move |choice| { let _ = sender.send(choice); }) {
            self.closing = Some((CloseTarget::Window { tab: first }, receiver));
        }
    }
}

impl eframe::App for Studio {
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        self.guard_unsaved(ctx);
        let focused = ctx.input(|input| input.focused);
        if focused && !self.focused && self.capture.is_none() {
            self.tools = model::discover(&self.state.tools);
            #[cfg(target_os = "macos")]
            if self.page == Page::Library { self.suite.scan(&self.state.tools); }
        }
        self.focused = focused;
        #[cfg(target_os = "macos")]
        self.update_suite(ctx);
        self.finish_folder_selection();
        #[cfg(target_os = "macos")]
        self.ai.poll(ctx);
        let previous_tab = self.visible_tab.take();
        self.sidebar(ctx, frame);
        self.header(ctx);
        if let Some(notice) = self.notice.clone() {
            egui::TopBottomPanel::bottom("notice")
                .frame(Frame::new().fill(SIDE).stroke(Stroke::new(1.0_f32, LINE)).inner_margin(Margin::symmetric(15, 4)))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(label(notice, 12.0, MUTE));
                        if ui.small_button("Kapat").clicked() { self.notice = None; }
                    });
                });
        }
        egui::CentralPanel::default().frame(Frame::new().fill(BACK).inner_margin(Margin::symmetric(26, 21)))
            .show(ctx, |ui| {
                match self.page {
                    Page::Home => self.project_page(ui),
                    Page::Library => {
                        egui::ScrollArea::vertical().id_salt("library").auto_shrink([false, false])
                            .show(ui, |ui| self.library(ui, ctx));
                    }
                    #[cfg(target_os = "macos")]
                    Page::Ai => {
                        egui::ScrollArea::vertical().id_salt("ai_workspace").auto_shrink([false, false])
                            .show(ui, |ui| self.ai_page(ui));
                    }
                    Page::Tool => self.selected_tool(ui, frame),
                }
            });
        if let Some(previous) = previous_tab.filter(|id| self.visible_tab.as_ref() != Some(id)) {
            if let Some(tab) = self.embedded.get(&previous) {
                tab.view.place(None, 1.0);
            }
        }
        self.dialog(ctx);
        #[cfg(target_os = "macos")]
        self.suite_dialog(ctx, frame);
        self.save();
        self.screen_capture(ctx);
    }
}

fn main() -> eframe::Result {
    #[cfg(target_os = "macos")]
    // A standalone local editor app is this same binary renamed to the editor's id.
    if let Some(editor) = std::env::current_exe().ok()
        .and_then(|exe| exe.file_name()?.to_str().and_then(craft_apps::local_editor)) {
        return editor_window::run(editor.id, std::env::args_os().nth(1).map(PathBuf::from));
    }
    let mut arguments = std::env::args_os().skip(1);
    let capture = match arguments.next() {
        #[cfg(target_os = "macos")]
        Some(flag) if flag == "--open-editor" => {
            let id = arguments.next().and_then(|id| id.into_string().ok()).unwrap_or_default();
            return editor_window::run(&id, arguments.next().map(PathBuf::from));
        }
        Some(flag) if flag == "--screenshot" => {
            match arguments.next() {
                Some(path) => Some(PathBuf::from(path)),
                None => { eprintln!("Kullanım  --screenshot <file.png>"); std::process::exit(2); }
            }
        }
        _ => None,
    };

    let capture_page = if capture.is_some() {
        match arguments.next().as_deref().and_then(std::ffi::OsStr::to_str) {
            None | Some("home") => Page::Home,
            Some("library") => Page::Library,
            #[cfg(target_os = "macos")]
            Some("suite") => Page::Library,
            _ => {
                eprintln!("Kullanım  --screenshot <file.png> [home|library|suite]");
                std::process::exit(2);
            }
        }
    } else {
        Page::Home
    };
    let viewport = egui::ViewportBuilder::default()
        .with_inner_size([1120.0, 760.0])
        .with_min_inner_size([850.0, 610.0])
        .with_active(capture.is_none());
    #[cfg(target_os = "windows")]
    let viewport = if capture.is_some() {
        viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom)
    } else {
        viewport
    };
    let mut options = eframe::NativeOptions { viewport, ..Default::default() };
    #[cfg(target_os = "macos")]
    if capture.is_some() {
        use winit::platform::macos::EventLoopBuilderExtMacOS;
        options.event_loop_builder = Some(Box::new(|builder| {
            builder.with_activate_ignoring_other_apps(false);
        }));
    }
    eframe::run_native("StudioCraft", options, Box::new(move |cc| {
        let capturing = capture.is_some();
        let mut studio = Studio::new(&cc.egui_ctx, capture);
        if capturing {
            if capture_page == Page::Library {
                studio.open_library(&cc.egui_ctx);
            } else {
                studio.page = capture_page;
            }
        }
        Ok(Box::new(studio))
    }))
}
