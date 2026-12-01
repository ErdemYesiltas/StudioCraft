mod client;
mod view;

use crate::design::*;
pub(crate) use client::StudioAction;
use client::{ComfyStatus, Message, Mode, Reply, Server};
use eframe::egui::{self, Ui};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Provider {
    Ollama,
    LmStudio,
    OpenAi,
    Compatible,
    Comfy,
}

impl Provider {
    fn title(self) -> &'static str {
        match self {
            Self::Ollama => "Ollama",
            Self::LmStudio => "LM Studio",
            Self::OpenAi => "OpenAI",
            Self::Compatible => "Uyumlu API",
            Self::Comfy => "ComfyUI",
        }
    }
}

enum ConnectionStatus {
    Models(Vec<String>),
    Comfy(ComfyStatus),
}

struct Connection {
    address: String,
    key: String,
    model: String,
    status: Option<Result<ConnectionStatus, String>>,
}

impl Connection {
    fn new(address: &str) -> Self {
        Self {
            address: address.into(),
            key: String::new(),
            model: String::new(),
            status: None,
        }
    }
}

enum Output {
    Checked(Provider, Result<ConnectionStatus, String>),
    Chat { prompt: String, reply: Reply },
    Media(Mode, Vec<(PathBuf, Option<egui::ColorImage>)>),
}

struct Asset {
    path: PathBuf,
    thumbnail: Option<egui::TextureHandle>,
}

struct Job {
    rx: mpsc::Receiver<Result<Output, String>>,
    cancel: Option<Arc<AtomicBool>>,
    pending: &'static str,
    obsolete: bool,
}

pub(crate) enum Event {
    Apply(StudioAction),
    OpenAsset(PathBuf),
    InsertToolNames,
}

pub struct Panel {
    mode: Mode,
    provider: Provider,
    cloud: Connection,
    comfy: Connection,
    local: Connection,
    lm_studio: Connection,
    compatible: Connection,
    media_provider: Provider,
    image_model: String,
    audio_model: String,
    voice: String,
    use_comfy: bool,
    studio_actions: bool,
    workflows: [Option<PathBuf>; 4],
    prompt: String,
    messages: Vec<Message>,
    proposal: Option<StudioAction>,
    assets: [Vec<Asset>; 4],
    job: Option<Job>,
    feedback: Option<(String, bool)>,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            mode: Mode::Chat,
            provider: Provider::Ollama,
            cloud: Connection::new("https://api.openai.com/v1"),
            comfy: Connection::new("http://127.0.0.1:8188"),
            local: Connection::new("http://127.0.0.1:11434/v1"),
            lm_studio: Connection::new("http://127.0.0.1:1234/v1"),
            compatible: Connection::new(""),
            media_provider: Provider::OpenAi,
            image_model: "gpt-image-1".into(),
            audio_model: "gpt-4o-mini-tts".into(),
            voice: "alloy".into(),
            use_comfy: false,
            studio_actions: false,
            workflows: Default::default(),
            prompt: String::new(),
            messages: Vec::new(),
            proposal: None,
            assets: Default::default(),
            job: None,
            feedback: None,
        }
    }
}

impl Panel {
    pub fn reset_project_context(&mut self) {
        self.messages.clear();
        self.proposal = None;
        self.assets.iter_mut().for_each(Vec::clear);
        self.feedback = None;
        self.prompt.clear();
        if let Some(job) = &mut self.job {
            job.obsolete = true;
            if let Some(cancel) = &job.cancel {
                cancel.store(true, Ordering::Relaxed);
            }
        }
    }

    pub fn feedback(&mut self, result: Result<String, String>) {
        self.feedback = Some(match result {
            Ok(status) => (status, false),
            Err(error) => (error, true),
        });
    }

    pub fn append_context(&mut self, text: &str) {
        if !self.prompt.is_empty() {
            self.prompt.push_str("\n\n");
        }
        self.prompt.push_str(text);
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.job else {
            return;
        };
        let output = match job.rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("AI isteği tamamlanamadı.".into()),
        };
        let obsolete = job.obsolete;
        self.job = None;
        if obsolete {
            return;
        }
        match output {
            Ok(Output::Checked(provider, result)) => {
                self.connection_mut(provider).status = Some(result);
            }
            Ok(Output::Chat { prompt, reply }) => {
                self.messages.push(Message {
                    role: "user",
                    content: prompt,
                });
                let text = if reply.text.is_empty() {
                    reply
                        .action
                        .as_ref()
                        .map(StudioAction::description)
                        .unwrap_or_default()
                } else {
                    reply.text
                };
                self.messages.push(Message {
                    role: "assistant",
                    content: text,
                });
                self.proposal = reply.action;
                if self.messages.len() > 80 {
                    self.messages.drain(..self.messages.len() - 80);
                }
                self.prompt.clear();
            }
            Ok(Output::Media(mode, paths)) => {
                let count = paths.len();
                self.assets[mode.media_index()] = paths
                    .into_iter()
                    .map(|(path, preview)| {
                        let thumbnail = preview.map(|image| {
                            ctx.load_texture(
                                path.to_string_lossy(),
                                image,
                                egui::TextureOptions::LINEAR,
                            )
                        });
                        Asset { path, thumbnail }
                    })
                    .collect();
                self.feedback(Ok(format!("{count} dosya proje klasörüne kaydedildi.")));
            }
            Err(error) => self.feedback(Err(error)),
        }
    }

    fn start(
        &mut self,
        ui: &Ui,
        pending: &'static str,
        cancel: Option<Arc<AtomicBool>>,
        run: impl FnOnce() -> Result<Output, String> + Send + 'static,
    ) {
        let (send, rx) = mpsc::channel();
        let ctx = ui.ctx().clone();
        self.feedback = None;
        match thread::Builder::new()
            .name("studiocraft-ai".into())
            .spawn(move || {
                let _ = send.send(run());
                ctx.request_repaint();
            }) {
            Ok(_) => {
                self.job = Some(Job {
                    rx,
                    cancel,
                    pending,
                    obsolete: false,
                })
            }
            Err(error) => self.feedback(Err(error.to_string())),
        }
    }

    fn uses_comfy(&self) -> bool {
        matches!(self.mode, Mode::Video | Mode::Model3d)
            || (self.mode != Mode::Chat && self.use_comfy)
    }

    fn active_provider(&self) -> Provider {
        if self.uses_comfy() {
            Provider::Comfy
        } else if self.mode == Mode::Chat {
            self.provider
        } else {
            self.media_provider
        }
    }

    fn connection(&self, provider: Provider) -> &Connection {
        match provider {
            Provider::Ollama => &self.local,
            Provider::LmStudio => &self.lm_studio,
            Provider::OpenAi => &self.cloud,
            Provider::Compatible => &self.compatible,
            Provider::Comfy => &self.comfy,
        }
    }

    fn connection_mut(&mut self, provider: Provider) -> &mut Connection {
        match provider {
            Provider::Ollama => &mut self.local,
            Provider::LmStudio => &mut self.lm_studio,
            Provider::OpenAi => &mut self.cloud,
            Provider::Compatible => &mut self.compatible,
            Provider::Comfy => &mut self.comfy,
        }
    }

    fn server(&self, provider: Provider) -> Result<Server, String> {
        let connection = self.connection(provider);
        let key = if provider == Provider::OpenAi && connection.key.trim().is_empty() {
            std::env::var("OPENAI_API_KEY").unwrap_or_default()
        } else {
            connection.key.clone()
        };
        if provider == Provider::OpenAi && key.trim().is_empty() {
            return Err(
                "OpenAI API anahtarını bu oturum için gir veya OPENAI_API_KEY kullan.".into(),
            );
        }
        Server::new(&connection.address, key)
    }

    fn check_connection(&mut self, ui: &Ui, provider: Provider) {
        match self.server(provider) {
            Ok(server) => {
                self.connection_mut(provider).status = None;
                self.start(ui, "Bağlantı denetleniyor…", None, move || {
                    let result = if provider == Provider::Comfy {
                        server.comfy_status().map(ConnectionStatus::Comfy)
                    } else {
                        server.models().map(ConnectionStatus::Models)
                    };
                    Ok(Output::Checked(provider, result))
                })
            }
            Err(error) => self.connection_mut(provider).status = Some(Err(error)),
        }
    }

    fn submit(&mut self, ui: &Ui, root: Option<&Path>) -> Result<(), String> {
        let prompt = self.prompt.trim().to_owned();
        if prompt.is_empty() {
            return Err("Önce bir istem yaz.".into());
        }
        let provider = self.active_provider();
        let server = self.server(provider)?;
        if self.mode == Mode::Chat {
            let model = self.connection(provider).model.trim().to_owned();
            if model.is_empty() {
                return Err("Bir model seç veya model kimliğini gir.".into());
            }
            let mut messages = self.messages[self.messages.len().saturating_sub(24)..].to_vec();
            messages.push(Message {
                role: "user",
                content: prompt.clone(),
            });
            let tools = self.studio_actions;
            self.proposal = None;
            self.start(ui, "Model yanıtı bekleniyor…", None, move || {
                let reply = server.chat(&model, &messages, tools)?;
                Ok(Output::Chat { prompt, reply })
            });
            return Ok(());
        }
        let root = root
            .ok_or("Üretim çıktıları için bir proje klasörü seç.")?
            .canonicalize()
            .map_err(|err| err.to_string())?;
        let mode = self.mode;
        self.assets[mode.media_index()].clear();
        if self.uses_comfy() {
            let path = self.workflows[mode.media_index()]
                .clone()
                .ok_or("ComfyUI API iş akışı seç.")?;
            let cancel = Arc::new(AtomicBool::new(false));
            let worker_cancel = Arc::clone(&cancel);
            self.start(
                ui,
                "ComfyUI üretimi sürüyor…",
                Some(cancel),
                move || {
                    let file = fs::File::open(path).map_err(|err| err.to_string())?;
                    let mut template = String::new();
                    file.take(2 * 1024 * 1024 + 1)
                        .read_to_string(&mut template)
                        .map_err(|err| err.to_string())?;
                    if template.len() > 2 * 1024 * 1024 {
                        return Err("İş akışı 2 MB sınırını aşıyor.".into());
                    }
                    server
                        .comfy(mode, &template, &prompt, &root, &worker_cancel)
                        .map(|paths| prepare_assets(mode, paths))
                },
            );
        } else {
            let model = if mode == Mode::Image {
                self.image_model.trim()
            } else {
                self.audio_model.trim()
            };
            if model.is_empty() {
                return Err("Bir model kimliği gir.".into());
            }
            let model = model.to_owned();
            let voice = self.voice.trim().to_owned();
            if mode == Mode::Audio && voice.is_empty() {
                return Err("Bir ses kimliği gir.".into());
            }
            self.start(ui, "API üretimi sürüyor…", None, move || {
                server
                    .direct_media(mode, &model, &prompt, &voice, &root)
                    .map(|paths| prepare_assets(mode, paths))
            });
        }
        Ok(())
    }

    pub fn ui(&mut self, ui: &mut Ui, root: Option<&Path>) -> Option<Event> {
        let busy = self.job.is_some();
        let project = root.map(|path| {
            path.file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
        });
        view::hero(ui, project.as_deref(), busy);
        ui.add_space(5.0);
        let previous_mode = self.mode;
        ui.add_enabled_ui(!busy, |ui| view::mode_picker(ui, &mut self.mode));
        if self.mode != previous_mode {
            self.feedback = None;
        }
        ui.add_space(9.0);

        let mut event = None;
        if ui.available_width() >= 780.0 {
            let width = ui.available_width();
            let settings_width = (width * 0.35).clamp(275.0, 340.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                ui.allocate_ui_with_layout(
                    egui::vec2(width - settings_width - 14.0, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| event = self.workbench_card(ui, root, busy),
                );
                ui.allocate_ui_with_layout(
                    egui::vec2(settings_width, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| self.connection_card(ui, root, busy),
                );
            });
        } else {
            self.connection_card(ui, root, busy);
            ui.add_space(9.0);
            event = self.workbench_card(ui, root, busy);
        }
        if self.mode != Mode::Chat {
            let assets = &self.assets[self.mode.media_index()];
            if !assets.is_empty() {
                ui.add_space(8.0);
                view::surface(ui, SIDE, |ui| {
                    view::heading(ui, "Proje çıktıları", Icon::Folder, MINT);
                    ui.horizontal_wrapped(|ui| {
                        for asset in assets {
                            let name = asset.path.file_name().unwrap_or_default().to_string_lossy();
                            ui.vertical(|ui| {
                                if let Some(thumbnail) = &asset.thumbnail {
                                    ui.image((thumbnail.id(), thumbnail.size_vec2()));
                                }
                                if ui
                                    .add(button(&name))
                                    .on_hover_text(asset.path.display().to_string())
                                    .clicked()
                                {
                                    event = Some(Event::OpenAsset(asset.path.clone()));
                                }
                            });
                        }
                    });
                });
            }
        }
        event
    }

    fn workbench_card(&mut self, ui: &mut Ui, root: Option<&Path>, busy: bool) -> Option<Event> {
        let mut event = None;
        let mode = view::MODES
            .iter()
            .find(|card| card.mode == self.mode)
            .expect("AI mode");
        view::surface(ui, SIDE, |ui| {
            view::heading(
                ui,
                if self.mode == Mode::Chat {
                    "Sohbet"
                } else {
                    "Üretim"
                },
                mode.icon,
                mode.color,
            );
            ui.add_space(5.0);
            event = self.workbench(ui, root, busy, mode.hint);
        });
        event
    }

    fn workbench(
        &mut self,
        ui: &mut Ui,
        root: Option<&Path>,
        busy: bool,
        hint: &str,
    ) -> Option<Event> {
        let mut event = None;
        if self.mode == Mode::Chat && !self.messages.is_empty() {
            egui::ScrollArea::vertical()
                .id_salt("ai_chat")
                .max_height(270.0)
                .stick_to_bottom(true)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for message in &self.messages {
                        let user = message.role == "user";
                        view::surface(ui, if user { PANEL } else { BACK }, |ui| {
                            ui.label(
                                label(
                                    if user { "Sen" } else { "AI" },
                                    11.5,
                                    if user { ACCENT } else { MINT },
                                )
                                .strong(),
                            );
                            ui.add(
                                egui::Label::new(label(&message.content, 13.0, TEXT))
                                    .wrap()
                                    .selectable(true),
                            );
                        });
                    }
                });
        }

        if self.mode == Mode::Chat {
            if self.studio_actions
                && ui
                    .add_enabled(!busy, button("Araç adlarını isteme ekle"))
                    .clicked()
            {
                event = Some(Event::InsertToolNames);
            }
            if let Some(description) = self.proposal.as_ref().map(StudioAction::description) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(label(description, 13.0, ACCENT));
                    if ui.add_enabled(!busy, button("Uygula")).clicked() {
                        event = self.proposal.take().map(Event::Apply);
                    } else if ui.add_enabled(!busy, button("Reddet")).clicked() {
                        self.proposal = None;
                    }
                });
            }
        }
        ui.add_enabled_ui(!busy, |ui| {
            ui.add(
                egui::TextEdit::multiline(&mut self.prompt)
                    .hint_text(hint)
                    .char_limit(18_000)
                    .desired_rows(5)
                    .desired_width(f32::INFINITY),
            );
            ui.horizontal_wrapped(|ui| {
                let title = if self.mode == Mode::Chat {
                    "Gönder"
                } else {
                    "Üret"
                };
                if ui
                    .add_enabled(
                        !self.prompt.trim().is_empty()
                            && (self.mode == Mode::Chat || root.is_some()),
                        primary(title),
                    )
                    .clicked()
                {
                    if let Err(error) = self.submit(ui, root) {
                        self.feedback(Err(error));
                    }
                }
                if self.mode == Mode::Chat
                    && !self.messages.is_empty()
                    && ui.add(button("Sohbeti temizle")).clicked()
                {
                    self.messages.clear();
                    self.proposal = None;
                    self.feedback = None;
                }
            });
        });
        if let Some(job) = &self.job {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.label(job.pending);
                if let Some(cancel) = &job.cancel {
                    if ui.add(button("Beklemeyi durdur")).clicked() {
                        cancel.store(true, Ordering::Relaxed);
                    }
                }
            });
        }
        if let Some((text, error)) = &self.feedback {
            ui.add(
                egui::Label::new(label(text, 13.0, if *error { ROSE } else { MINT }))
                    .wrap()
                    .selectable(true),
            );
        }
        event
    }

    fn connection_card(&mut self, ui: &mut Ui, root: Option<&Path>, busy: bool) {
        view::surface(ui, PANEL, |ui| {
            view::heading(ui, "Bağlantı", Icon::Globe, view::BLUE);
            ui.add_enabled_ui(!busy, |ui| self.settings_ui(ui, root));
        });
    }

    fn settings_ui(&mut self, ui: &mut Ui, root: Option<&Path>) {
        if matches!(self.mode, Mode::Image | Mode::Audio) {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.use_comfy, false, "Doğrudan API");
                ui.selectable_value(&mut self.use_comfy, true, "ComfyUI");
            });
        }
        let before = self.active_provider();
        if !self.uses_comfy() {
            ui.horizontal_wrapped(|ui| {
                if self.mode == Mode::Chat {
                    for provider in [
                        Provider::Ollama,
                        Provider::LmStudio,
                        Provider::OpenAi,
                        Provider::Compatible,
                    ] {
                        ui.selectable_value(&mut self.provider, provider, provider.title());
                    }
                } else {
                    for provider in [Provider::OpenAi, Provider::Compatible] {
                        ui.selectable_value(&mut self.media_provider, provider, provider.title());
                    }
                }
            });
        }
        let provider = self.active_provider();
        if self.mode == Mode::Chat && provider != before {
            self.messages.clear();
            self.proposal = None;
            self.feedback = None;
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(label(provider.title(), 14.0, TEXT).strong());
            let (message, color) = match &self.connection(provider).status {
                Some(Ok(_)) => ("Erişilebilir", MINT),
                Some(Err(_)) => ("Bağlantı hatası", ROSE),
                None => ("Denetlenmedi", MUTE),
            };
            crate::catalog_view::chip(ui, message, color);
        });

        if provider == Provider::Comfy {
            ui.horizontal_wrapped(|ui| {
                for (name, address) in [
                    ("Desktop · 8000", "http://127.0.0.1:8000"),
                    ("Yerel · 8188", "http://127.0.0.1:8188"),
                ] {
                    if ui
                        .selectable_label(self.comfy.address == address, name)
                        .clicked()
                        && self.comfy.address != address
                    {
                        self.comfy.address = address.into();
                        self.comfy.key.clear();
                        self.comfy.status = None;
                    }
                }
            });
        }
        let connection = self.connection_mut(provider);
        if provider != Provider::OpenAi
            && input(ui, "Sunucu adresi", &mut connection.address, false)
        {
            connection.key.clear();
            connection.status = None;
            if self.provider == provider {
                self.messages.clear();
                self.proposal = None;
            }
        }
        if provider != Provider::Ollama {
            let title = if provider == Provider::OpenAi {
                "OpenAI anahtarı (bu oturum)"
            } else {
                "API anahtarı (isteğe bağlı)"
            };
            if input(ui, title, &mut self.connection_mut(provider).key, true) {
                self.connection_mut(provider).status = None;
            }
        }
        ui.horizontal_wrapped(|ui| {
            let title = if self.mode == Mode::Chat {
                "Modelleri getir"
            } else {
                "Bağlantıyı denetle"
            };
            if ui.add(button(title)).clicked() {
                self.check_connection(ui, provider);
            }
            if provider == Provider::LmStudio && ui.add(button("LM Studio’yu aç")).clicked() {
                self.feedback(
                    open_local_app("LM Studio.app").map(|_| "LM Studio açıldı.".to_owned()),
                );
            }
            if provider == Provider::Comfy && ui.add(button("Comfy Desktop’ı aç")).clicked() {
                self.feedback(
                    open_local_app("Comfy Desktop.app").map(|_| "Comfy Desktop açıldı.".to_owned()),
                );
            }
        });
        match &self.connection(provider).status {
            Some(Ok(ConnectionStatus::Models(models))) => {
                ui.label(label(
                    format!("{} model erişilebilir", models.len()),
                    12.0,
                    MINT,
                ));
            }
            Some(Ok(ConnectionStatus::Comfy(status))) => {
                ui.horizontal_wrapped(|ui| {
                    crate::catalog_view::chip(ui, &format!("{} çalışıyor", status.running), MINT);
                    crate::catalog_view::chip(ui, &format!("{} sırada", status.queued), view::GOLD);
                });
                if let Some(version) = &status.version {
                    ui.label(label(format!("ComfyUI {version}"), 12.0, MUTE));
                }
                if let Some(device) = &status.device {
                    ui.add(egui::Label::new(label(device, 11.5, MUTE)).truncate())
                        .on_hover_text(device);
                }
            }
            Some(Err(error)) => {
                ui.add(egui::Label::new(label(error, 12.0, ROSE)).wrap());
            }
            None => {
                if provider == Provider::LmStudio {
                    ui.label(label(
                        "LM Studio’nun Developer bölümünde yerel sunucuyu başlat.",
                        11.5,
                        MUTE,
                    ));
                }
            }
        }
        ui.separator();
        if provider == Provider::Comfy {
            let workflow = &mut self.workflows[self.mode.media_index()];
            if ui.add(button("API iş akışı seç")).clicked() {
                if let Some(path) = crate::host::pick(2, root) {
                    *workflow = Some(path);
                }
            }
            if let Some(path) = workflow {
                ui.add(
                    egui::Label::new(label(
                        path.file_name().unwrap_or_default().to_string_lossy(),
                        12.0,
                        TEXT,
                    ))
                    .truncate(),
                )
                .on_hover_text(path.display().to_string());
            }
            ui.label(label("API biçimindeki JSON’u seç. Pozitif giriş algılanır. Özel akışlarda {{prompt}} kullan.", 11.5, MUTE));
        } else if self.mode == Mode::Chat {
            let connection = self.connection_mut(provider);
            input(ui, "Model kimliği", &mut connection.model, false);
            if let Some(Ok(ConnectionStatus::Models(models))) = &connection.status {
                if !models.is_empty() {
                    egui::ComboBox::from_id_salt("ai_models")
                        .width(ui.available_width() - 12.0)
                        .selected_text(if connection.model.is_empty() {
                            "Listeden model seç"
                        } else {
                            &connection.model
                        })
                        .show_ui(ui, |ui| {
                            for model in models {
                                ui.selectable_value(&mut connection.model, model.clone(), model);
                            }
                        });
                }
            }
            ui.checkbox(&mut self.studio_actions, "StudioCraft işlemleri önerebilir");
        } else if self.mode == Mode::Image {
            input(ui, "Görsel modeli", &mut self.image_model, false);
        } else {
            input(ui, "Ses modeli", &mut self.audio_model, false);
            input(ui, "Ses kimliği", &mut self.voice, false);
        }
        if self.mode != Mode::Chat && root.is_none() {
            ui.label(label(
                "Üretim dosyaları için proje klasörü seç.",
                11.5,
                view::GOLD,
            ));
        }
    }
}

fn prepare_assets(mode: Mode, paths: Vec<PathBuf>) -> Output {
    let mut budget = 4;
    let assets = paths
        .into_iter()
        .map(|path| {
            let preview = if budget > 0 {
                png_thumbnail(&path).inspect(|_| budget -= 1)
            } else {
                None
            };
            (path, preview)
        })
        .collect();
    Output::Media(mode, assets)
}

fn png_thumbnail(path: &Path) -> Option<egui::ColorImage> {
    let png = path.extension()?.to_str()?.eq_ignore_ascii_case("png");
    if !png || fs::metadata(path).ok()?.len() > 16 * 1024 * 1024 {
        return None;
    }
    let mut reader = image::ImageReader::open(path).ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(80 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?.thumbnail(172, 118).to_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    ))
}

fn open_local_app(name: &str) -> Result<(), String> {
    let system = Path::new("/Applications").join(name);
    let user = crate::model::home().join("Applications").join(name);
    let path = [system, user]
        .into_iter()
        .find(|path| path.is_dir())
        .ok_or("Uygulama bu Mac’in Applications klasörlerinde bulunamadı.")?;
    crate::host::show(path)
}

fn input(ui: &mut Ui, title: &str, value: &mut String, password: bool) -> bool {
    let caption = ui.label(label(title, 12.0, MUTE));
    ui.add(
        egui::TextEdit::singleline(value)
            .password(password)
            .char_limit(2048)
            .desired_width(ui.available_width())
            .font(if password {
                egui::TextStyle::Body
            } else {
                egui::TextStyle::Monospace
            }),
    )
    .labelled_by(caption.id)
    .changed()
}
