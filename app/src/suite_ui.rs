use super::{
    catalog_view as catalog, design::*, host, model, suite, suite_details, suite_readme, Studio,
};
use eframe::egui::{self, Context};
use std::{collections::HashMap, sync::mpsc, thread, time::Duration};

type CatalogResult = Result<HashMap<String, suite::Release>, String>;

enum JobEvent {
    Progress(String),
    Finished(Result<String, String>),
}

struct Job {
    status: String,
    result: Option<Result<String, String>>,
    receiver: Option<mpsc::Receiver<JobEvent>>,
}

impl Job {
    fn poll(&mut self) -> bool {
        let Some(receiver) = &self.receiver else {
            return false;
        };
        let result = loop {
            match receiver.try_recv() {
                Ok(JobEvent::Progress(status)) => self.status = status,
                Ok(JobEvent::Finished(result)) => break result,
                Err(mpsc::TryRecvError::Disconnected) => break Err("İşlem tamamlanamadı.".into()),
                Err(mpsc::TryRecvError::Empty) => return false,
            }
        };
        self.result = Some(result);
        self.receiver = None;
        true
    }

    fn running(&self) -> bool {
        self.receiver.is_some()
    }

    fn badge(&self) -> (&str, egui::Color32) {
        match &self.result {
            Some(Ok(_)) => ("Tamamlandı", MINT),
            Some(Err(_)) => ("İşlem başarısız", ROSE),
            None => (&self.status, catalog::GOLD),
        }
    }

    fn message(&self) -> &str {
        match &self.result {
            Some(Ok(message) | Err(message)) => message,
            None => &self.status,
        }
    }
}

enum DetailsTarget {
    Suite(&'static suite::Entry, Option<suite::Installed>),
    Library(model::Tool, Option<&'static suite::Entry>),
}

#[derive(Default)]
pub struct Suite {
    installed: HashMap<String, Vec<suite::Installed>>,
    releases: HashMap<String, suite::Release>,
    catalog: Option<mpsc::Receiver<CatalogResult>>,
    jobs: HashMap<&'static str, Job>,
    checked: bool,
    details: Option<DetailsTarget>,
    anicraft_preview: Option<egui::TextureHandle>,
    showing_readme: bool,
    readmes: suite_readme::Readmes,
    catalog_status: String,
    confirm_trash: Option<(&'static suite::Entry, suite::Installed)>,
}

impl Suite {
    pub fn catalog_pending(&self) -> bool {
        self.catalog.is_some()
    }

    pub fn scan(&mut self, tools: &[model::Tool]) {
        self.installed = suite::discover(tools);
    }

    pub fn has_release(&self, entry: &suite::Entry) -> bool {
        self.releases.contains_key(&entry.id)
    }

    pub fn can_update(&self, entry: &suite::Entry, copy: &suite::Installed) -> bool {
        self.releases
            .get(&entry.id)
            .is_some_and(|release| release.newer_than(copy))
    }

    pub fn copies(&self, entry: &suite::Entry) -> &[suite::Installed] {
        self.installed
            .get(&entry.id)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    pub fn manages_copy(&self, path: &std::path::Path) -> bool {
        self.installed
            .values()
            .flatten()
            .any(|copy| copy.path == path)
    }

    fn busy(&self, id: &str) -> bool {
        self.jobs.get(id).is_some_and(Job::running)
    }

    fn start_job(
        &mut self,
        ctx: &Context,
        id: &'static str,
        initial: &str,
        task: impl FnOnce(&dyn Fn(&str)) -> Result<String, String> + Send + 'static,
    ) {
        if self.busy(id) {
            return;
        }
        let (send, receive) = mpsc::channel();
        let ctx = ctx.clone();
        let launched = thread::Builder::new().spawn(move || {
            let result = task(&|status| {
                let _ = send.send(JobEvent::Progress(status.into()));
                ctx.request_repaint();
            });
            let _ = send.send(JobEvent::Finished(result));
            ctx.request_repaint();
        });
        let job = match launched {
            Ok(_) => Job {
                status: initial.into(),
                result: None,
                receiver: Some(receive),
            },
            Err(error) => Job {
                status: String::new(),
                result: Some(Err(format!("İşlem başlatılamadı. {error}"))),
                receiver: None,
            },
        };
        self.jobs.insert(id, job);
    }

    fn check(&mut self, ctx: &Context) {
        if self.catalog_pending() {
            return;
        }
        self.checked = true;
        self.catalog_status = "İmzalı yayın kataloğu kontrol ediliyor…".into();
        let (send, receive) = mpsc::channel();
        let ctx = ctx.clone();
        match thread::Builder::new().spawn(move || {
            let _ = send.send(suite::releases());
            ctx.request_repaint();
        }) {
            Ok(_) => self.catalog = Some(receive),
            Err(error) => self.catalog_status = format!("Katalog denetimi başlatılamadı. {error}"),
        }
    }

    fn poll(&mut self) -> bool {
        let catalog = self
            .catalog
            .as_ref()
            .and_then(|receiver| match receiver.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("Katalog denetimi tamamlanamadı.".into()))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            });
        if let Some(result) = catalog {
            self.catalog = None;
            match result {
                Ok(releases) => {
                    self.releases = releases;
                    self.catalog_status.clear();
                }
                Err(error) => self.catalog_status = format!("Güncel katalog alınamadı. {error}"),
            }
        }

        let mut finished = false;
        for job in self.jobs.values_mut() {
            finished |= job.poll();
        }
        finished
    }
}

impl Studio {
    pub fn load_suite_catalog(&mut self, ctx: &Context) {
        self.suite.scan(&self.state.tools);
        if !self.suite.checked {
            self.suite.check(ctx);
        }
    }

    pub fn update_suite(&mut self, ctx: &Context) {
        if self.suite.poll() {
            self.suite.scan(&self.state.tools);
            self.tools = model::discover(&self.state.tools);
        }
        if self.suite.catalog_pending() || self.suite.jobs.values().any(Job::running) {
            ctx.request_repaint_after(Duration::from_millis(150));
        }
    }

    fn install_suite(
        &mut self,
        ctx: &Context,
        entry: &'static suite::Entry,
        installed: Option<suite::Installed>,
    ) {
        let Some(release) = self.suite.releases.get(&entry.id).cloned() else {
            return;
        };
        self.suite
            .start_job(ctx, &entry.id, "Hazırlanıyor", move |progress| {
                suite::install(entry, &release, installed.as_ref(), progress).map(|_| {
                    if installed.is_some() {
                        format!("{} {} sürümüne güncellendi.", entry.title, release.version)
                    } else {
                        format!("{} {} kuruldu.", entry.title, release.version)
                    }
                })
            });
    }

    pub fn suite_refresh_button(&mut self, ui: &mut egui::Ui, ctx: &Context) {
        if ui
            .add_enabled(
                !self.suite.catalog_pending(),
                button("Güncellemeleri denetle"),
            )
            .clicked()
        {
            self.tools = model::discover(&self.state.tools);
            self.suite.scan(&self.state.tools);
            self.suite.check(ctx);
        }
    }

    pub fn suite_status(&self, ui: &mut egui::Ui) {
        if !self.suite.catalog_status.is_empty() {
            ui.horizontal_wrapped(|ui| {
                if self.suite.catalog_pending() {
                    ui.spinner();
                }
                ui.label(label(self.suite.catalog_status.as_str(), 12.0, MUTE));
            });
        }
        let active = self.suite.jobs.values().filter(|job| job.running()).count();
        if active > 0 {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(label(
                    format!("{active} uygulama işlemi sürüyor"),
                    12.0,
                    MUTE,
                ));
            });
        }
    }

    pub fn suite_card(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &Context,
        entry: &'static suite::Entry,
        installed: Option<&suite::Installed>,
        profile: &catalog::Profile,
    ) {
        let release = self.suite.releases.get(&entry.id);
        let has_release = release.is_some();
        let can_update =
            installed.is_some_and(|copy| release.is_some_and(|release| release.newer_than(copy)));
        let version = match (installed, release) {
            (Some(app), Some(release)) if can_update => {
                format!("{} → {}", app.version, release.version)
            }
            (Some(app), _) if !app.version.is_empty() => app.version.clone(),
            (Some(_), _) => "Sürüm bilinmiyor".into(),
            (None, Some(release)) => format!("macOS {}", release.version),
            (None, None) if self.suite.catalog_pending() => "Yayın aranıyor…".into(),
            (None, None) => "DMG bulunamadı".into(),
        };
        let tool_id = installed.map(|app| model::Tool::mac_id(&app.path));
        let bundled_id = self.bundled_tool(&entry.id).map(|tool| tool.id.clone());
        let enabled = tool_id
            .as_ref()
            .is_some_and(|id| self.state.workspace().enabled.contains(id));
        let job = self.suite.jobs.get(entry.id.as_str());
        let busy = job.is_some_and(Job::running);
        let job_badge = job
            .filter(|job| !matches!(job.result, Some(Ok(_))))
            .map(|job| {
                let (text, color) = job.badge();
                (text.to_owned(), color, job.message().to_owned())
            });
        catalog::card(
            ui,
            &entry.title,
            profile,
            |ui| {
                catalog::chip(ui, "Mac", catalog::BLUE);
                if bundled_id.is_some() {
                    catalog::chip(ui, "Sekmede", MINT);
                } else if installed.is_some() {
                    catalog::chip(ui, "Ayrı pencere", MUTE);
                }
                if enabled {
                    catalog::chip(ui, "Stüdyoda", MINT);
                }
                let (status, color) = if can_update {
                    ("Güncelleme var", catalog::GOLD)
                } else if installed.is_some() {
                    ("Kurulu", MINT)
                } else {
                    ("Kurulu değil", MUTE)
                };
                if busy {
                    ui.spinner();
                }
                if let Some((text, color, message)) = &job_badge {
                    ui.label(label(text, 11.5, *color).strong())
                        .on_hover_text(message);
                } else {
                    catalog::chip(ui, status, color);
                }
                ui.label(label(version, 11.5, MUTE));
            },
            |ui| {
                let idle = !busy;
                if let Some(app) = installed {
                    if can_update && ui.add_enabled(idle, primary("Güncelle")).clicked() {
                        self.install_suite(ctx, entry, Some(app.clone()));
                    }
                    if ui.add(primary(if bundled_id.is_some() { "Sekmede aç" } else { "Ayrı pencerede aç" })).clicked() {
                        self.open_suite_copy(&entry.id, &app.path);
                    }
                    ui.add_enabled_ui(idle, |ui| {
                        ui.menu_button("İşlemler", |ui| {
                            if let Some(id) = &tool_id {
                                if enabled {
                                    if ui.button("Devre dışı bırak").clicked() {
                                        ui.close_menu();
                                        self.close_tab(id, true);
                                    }
                                } else {
                                    if ui.button("Stüdyoya ekle").clicked() {
                                        ui.close_menu();
                                        self.enable_tool(id);
                                        self.notice =
                                            Some(format!("{} stüdyoya eklendi.", entry.title));
                                    }
                                    if ui.button("Etkinleştir ve aç").clicked() {
                                        ui.close_menu();
                                        self.enable_tool(id);
                                        self.open_suite_copy(&entry.id, &app.path);
                                    }
                                }
                            }
                            if bundled_id.is_some() && ui.button("Mac sürümünü aç").clicked() {
                                ui.close_menu();
                                let result = host::launch_app(&app.path, self.state.workspace().folder.as_deref(), None);
                                self.record(result, "");
                            }
                            if ui.button("Finder’da göster").clicked() {
                                ui.close_menu();
                                self.record(host::reveal(&app.path), "");
                            }
                            if ui.button("Çöp Sepeti’ne taşı").clicked() {
                                ui.close_menu();
                                self.suite.confirm_trash = Some((entry, app.clone()));
                            }
                        });
                    });
                } else {
                    if let Some(id) = &bundled_id {
                        if ui.add(primary("Sekmede aç")).clicked() {
                            self.open_tool(id);
                        }
                    }
                    if has_release && ui.add_enabled(idle, button("Kur")).clicked() {
                        self.install_suite(ctx, entry, None);
                    }
                }
                if ui.add(button("Ayrıntılar")).clicked() {
                    self.suite.showing_readme = false;
                    self.suite.details = Some(DetailsTarget::Suite(entry, installed.cloned()));
                }
            },
        );
    }

    pub fn open_library_details(&mut self, ctx: &Context, tool: model::Tool) {
        let entry = suite::library_entry(&tool);
        if entry.is_some() && !self.suite.checked {
            self.suite.scan(&self.state.tools);
            self.suite.check(ctx);
        }
        self.suite.showing_readme = false;
        self.suite.details = Some(DetailsTarget::Library(tool, entry));
    }

    fn suite_details(&mut self, ctx: &Context, frame: &eframe::Frame) {
        let Some(target) = self.suite.details.take() else {
            return;
        };
        let (entry, original_path, tool) = match &target {
            DetailsTarget::Suite(entry, installed) => {
                (Some(*entry), installed.as_ref().map(|app| &app.path), None)
            }
            DetailsTarget::Library(tool, entry) => {
                let path = match &tool.kind {
                    model::ToolKind::MacApp(path) => Some(path),
                    _ => None,
                };
                (*entry, path, Some(tool))
            }
        };
        let id = entry.map(|entry| entry.id.as_str()).unwrap_or_default();
        let title = tool
            .map(|tool| tool.title.as_str())
            .or_else(|| entry.map(|entry| entry.title.as_str()))
            .expect("details have a title");
        let tool_repo = tool.and_then(|tool| {
            let model::ToolKind::Web(address) = &tool.kind else {
                return None;
            };
            let url = url::Url::parse(address).ok()?;
            if url.scheme() != "https"
                || url.host_str() != Some("github.com")
                || url.port().is_some()
                || !url.username().is_empty()
                || url.password().is_some()
            {
                return None;
            }
            let mut parts = url.path_segments()?.filter(|part| !part.is_empty());
            let (owner, project) = (parts.next()?, parts.next()?);
            let valid = |part: &str| {
                part.bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
            };
            (parts.next().is_none() && valid(owner) && valid(project))
                .then(|| format!("{owner}/{project}"))
        });
        let repo = entry
            .map(|entry| entry.repo.as_str())
            .filter(|repo| !repo.is_empty())
            .or(tool_repo.as_deref());
        let installed = self
            .suite
            .installed
            .get(id)
            .and_then(|copies| {
                if let Some(path) = original_path {
                    copies.iter().find(|copy| &copy.path == path)
                } else {
                    copies.first()
                }
            })
            .cloned();
        let release = self.suite.releases.get(id).cloned();
        let bundled_id = format!("craft:{id}");
        let bundled = self.tools.iter().any(|tool| tool.id == bundled_id);
        let profile = tool
            .map(catalog::tool_profile)
            .or_else(|| catalog::craft_profile(id))
            .unwrap_or_else(|| {
                catalog::profile(
                    "Craft uygulaması",
                    "Craft Suite macOS uygulaması.",
                    Icon::App,
                    VIOLET,
                )
            });
        let feature_id = if tool.is_some_and(|tool| tool.id == "craft:craft-anything") {
            "craft-anything-web"
        } else {
            id
        };
        let anicraft_preview = if id == "anicraft" {
            self.suite
                .anicraft_preview
                .get_or_insert_with(|| {
                    let image =
                        image::load_from_memory(include_bytes!("../assets/anicraft-stage.png"))
                            .expect("bundled AniCraft preview")
                            .to_rgba8();
                    let size = [image.width() as usize, image.height() as usize];
                    ctx.load_texture(
                        "anicraft_stage",
                        egui::ColorImage::from_rgba_unmultiplied(size, &image),
                        egui::TextureOptions::LINEAR,
                    )
                })
                .clone()
                .into()
        } else {
            None
        };

        let mut close = false;
        let modal = egui::Modal::new(egui::Id::new(("suite_details", id, tool.map(|tool| &tool.id)))).show(ctx, |ui| {
            let screen = ctx.screen_rect();
            let width = (screen.width() - 60.0).min(760.0);
            ui.set_width(width);
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(47.0), egui::Sense::hover());
                emblem(ui.painter(), rect, profile.icon, profile.color);
                ui.vertical(|ui| {
                    ui.label(label(title, 25.0, TEXT).strong());
                    catalog::chip(ui, profile.category, profile.color);
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.add(button("Kapat")).clicked();
                });
            });
            if repo.is_some() {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.suite.showing_readme, false, "Genel bakış");
                    ui.selectable_value(&mut self.suite.showing_readme, true, "README");
                });
            }
            ui.separator();

            let body_height = (screen.height() - 220.0).clamp(220.0, 485.0);
            if let Some(repo) = repo.filter(|_| self.suite.showing_readme) {
                self.suite.readmes.show(ui, frame, repo, body_height);
                return;
            }
            self.suite.readmes.hide();

            egui::ScrollArea::vertical().id_salt(id)
                .max_height(body_height)
                .auto_shrink([false, true]).show(ui, |ui| {
                ui.columns(2, |columns| {
                    let [overview, delivery] = columns else { unreachable!() };
                    overview.label(label(profile.description, 14.0, TEXT));
                    let features = suite_details::features(feature_id);
                    if !features.is_empty() {
                        overview.add_space(5.0);
                        overview.label(label("Neler yapabilirsin?", 16.0, TEXT).strong());
                    }
                    for (title, description) in features {
                        egui::Frame::new().fill(SIDE).corner_radius(8)
                            .inner_margin(egui::Margin::same(9)).show(overview, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(label(*title, 13.0, profile.color).strong());
                            ui.add(egui::Label::new(label(*description, 12.0, MUTE)).wrap());
                        });
                    }

                    if let Some(tool) = tool {
                        delivery.label(label("Stüdyo aracı", 16.0, TEXT).strong());
                        delivery.horizontal_wrapped(|ui| {
                            let active = self.state.workspace().enabled.contains(&tool.id);
                            catalog::chip(ui, self.open_location(tool), catalog::BLUE);
                            if active { catalog::chip(ui, "Stüdyoda", MINT); }
                        });
                        let source = match &tool.kind {
                            model::ToolKind::MacApp(path) | model::ToolKind::Html(path) => {
                                Some(path.display().to_string())
                            }
                            model::ToolKind::Web(url) => Some(url.clone()),
                            _ => None,
                        };
                        if let Some(source) = source {
                            delivery.add(egui::Label::new(label(source, 11.5, MUTE)).wrap());
                        }
                        let active = self.state.workspace().enabled.contains(&tool.id);
                        if delivery.add(primary(if active { "Aç" } else { "Etkinleştir ve aç" })).clicked() {
                            self.enable_tool(&tool.id);
                            self.open_tool(&tool.id);
                            close = true;
                        }
                        if entry.is_none() { return; }
                        delivery.separator();
                    }
                    let Some(entry) = entry else { return; };
                    delivery.label(label("macOS kurulumu", 16.0, TEXT).strong());
                    if let Some(installed) = &installed {
                        let version = if installed.version.is_empty() { "Sürüm bilinmiyor" } else { &installed.version };
                        catalog::chip(delivery, &format!("Kurulu · {version}"), MINT);
                        delivery.add(egui::Label::new(label(installed.path.display().to_string(), 11.5, MUTE)).wrap());
                    } else {
                        catalog::chip(delivery, "Kurulu değil", MUTE);
                    }
                    if let Some(release) = &release {
                        let date = release.published_at.as_deref().and_then(|value| value.split_once('T'))
                            .map(|(date, _)| date);
                        let version_line = match date {
                            Some(date) => format!("Kararlı sürüm {} · {date}", release.version),
                            None => format!("Kararlı sürüm {}", release.version),
                        };
                        delivery.label(label(version_line, 12.0, TEXT));
                        delivery.add(egui::Label::new(label(release.package_name.as_str(), 11.5, MUTE)).wrap());
                    } else {
                        let status = if self.suite.catalog_pending() { "macOS yayını denetleniyor…" }
                            else { "Katalogda doğrudan kurulabilir bir macOS paketi bulunamadı." };
                        delivery.label(label(status, 12.0, MUTE));
                    }
                    delivery.horizontal_wrapped(|ui| {
                        let idle = !self.suite.busy(&entry.id);
                        if let Some(app) = &installed {
                            if release.as_ref().is_some_and(|release| release.newer_than(app))
                                && ui.add_enabled(idle, primary("Güncelle")).clicked() {
                                self.install_suite(ctx, entry, Some(app.clone()));
                            }
                            if ui.add_enabled(idle, button("Finder’da göster")).clicked() {
                                self.record(host::reveal(&app.path), "");
                            }
                            if tool.is_none() && ui.add(primary(if bundled { "Sekmede aç" } else { "Ayrı pencerede aç" })).clicked() {
                                self.open_suite_copy(&entry.id, &app.path);
                                close = true;
                            }
                        } else if release.is_some() && ui.add_enabled(idle, primary("Kur")).clicked() {
                            self.install_suite(ctx, entry, None);
                        }
                        if tool.is_none() && installed.is_none() && bundled && ui.add(button("Sekmede aç")).clicked() {
                            self.open_tool(&bundled_id);
                            close = true;
                        }
                    });
                    if let Some(job) = self.suite.jobs.get(entry.id.as_str()) {
                        delivery.horizontal_wrapped(|ui| {
                            if job.running() { ui.spinner(); }
                            ui.label(label(job.message(), 11.5, job.badge().1));
                        });
                    }
                    delivery.separator();
                    delivery.label(label("GitHub’da yayınlar", 14.0, TEXT).strong());
                    delivery.label(label("Sürüm notları, eski sürümler ve diğer platform paketleri tarayıcıda açılır.", 12.0, MUTE));
                    delivery.horizontal_wrapped(|ui| {
                        if let Some(release) = &release {
                            if ui.add(button("Bu sürümün notları ↗")).clicked() {
                                self.record(host::show(&release.notes_url), "");
                            }
                        }
                        if ui.add(button("Tüm GitHub sürümleri ↗")).clicked() {
                            self.record(host::show(format!("https://github.com/{}/releases", entry.repo)), "");
                        }
                    });
                    if anicraft_preview.is_some() {
                        delivery.add_space(4.0);
                    }
                    if let Some(texture) = &anicraft_preview {
                        let image_width = delivery.available_width();
                        let size = texture.size_vec2() * (image_width / texture.size_vec2().x);
                        delivery.add(egui::Image::new((texture.id(), size)).corner_radius(8));
                        delivery.label(label("AniCraft örnek sahnesi · ArtCraft basın kiti", 11.0, MUTE));
                    }
                });
            });
        });
        if !close && !modal.should_close() {
            self.suite.details = Some(target);
        } else {
            self.suite.readmes.close();
        }
    }

    pub fn suite_dialog(&mut self, ctx: &Context, frame: &eframe::Frame) {
        self.suite_details(ctx, frame);
        let Some((entry, app)) = self.suite.confirm_trash.take() else {
            return;
        };
        let mut answer = None;
        egui::Modal::new(egui::Id::new("suite_trash")).show(ctx, |ui| {
            ui.set_max_width(440.0);
            ui.heading(format!("{} Çöp Sepeti’ne taşınsın mı?", entry.title));
            ui.label(app.path.display().to_string());
            ui.label("Uygulamayı Finder’daki Çöp Sepeti’nden geri alabilirsin.");
            ui.horizontal(|ui| {
                if ui.button("Vazgeç").clicked() {
                    answer = Some(false);
                }
                if ui.add(primary("Çöp Sepeti’ne taşı")).clicked() {
                    answer = Some(true);
                }
            });
        });
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            return;
        }
        match answer {
            Some(true) => {
                self.suite.start_job(
                    ctx,
                    &entry.id,
                    "Çöp Sepeti’ne taşınıyor",
                    move |_| {
                        suite::trash(entry, &app)
                            .map(|_| format!("{} Çöp Sepeti’ne taşındı.", entry.title))
                    },
                );
            }
            Some(false) => {}
            None => self.suite.confirm_trash = Some((entry, app)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_apps_run_together_and_keep_their_results() {
        let mut suite = Suite::default();
        let ctx = Context::default();
        let (ready, wait_for_start) = mpsc::channel();
        let (first_done, finish_first) = mpsc::channel();
        let (second_done, finish_second) = mpsc::channel();
        let first_ready = ready.clone();

        suite.start_job(&ctx, "first", "Starting", move |progress| {
            progress("Downloading first");
            first_ready.send("first").unwrap();
            finish_first.recv_timeout(Duration::from_secs(5)).unwrap();
            Ok("First installed".into())
        });
        suite.start_job(&ctx, "first", "Duplicate", |_| Ok("Duplicate".into()));
        suite.start_job(&ctx, "second", "Starting", move |progress| {
            progress("Downloading second");
            ready.send("second").unwrap();
            finish_second.recv_timeout(Duration::from_secs(5)).unwrap();
            Err("Second failed".into())
        });

        let mut started = [
            wait_for_start.recv_timeout(Duration::from_secs(2)).unwrap(),
            wait_for_start.recv_timeout(Duration::from_secs(2)).unwrap(),
        ];
        started.sort_unstable();
        assert_eq!(started, ["first", "second"]);
        assert!(!suite.poll());
        assert_eq!(suite.jobs["first"].message(), "Downloading first");
        assert_eq!(suite.jobs["second"].message(), "Downloading second");

        let (catalog_sender, catalog_receiver) = mpsc::channel();
        suite.catalog = Some(catalog_receiver);
        second_done.send(()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while suite.busy("second") && std::time::Instant::now() < deadline {
            suite.poll();
            thread::yield_now();
        }
        assert!(!suite.busy("second"));
        assert!(suite.busy("first"));
        assert!(suite.catalog_pending());

        catalog_sender.send(Ok(HashMap::new())).unwrap();
        suite.poll();
        assert!(!suite.catalog_pending());
        assert!(suite.busy("first"));

        first_done.send(()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while suite.busy("first") && std::time::Instant::now() < deadline {
            suite.poll();
            thread::yield_now();
        }
        assert_eq!(
            suite.jobs["first"].result,
            Some(Ok("First installed".into()))
        );
        assert_eq!(
            suite.jobs["second"].result,
            Some(Err("Second failed".into()))
        );
    }
}
