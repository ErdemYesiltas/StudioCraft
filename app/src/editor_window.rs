use crate::{craft_apps, design, host};
use eframe::egui::{self, Context};
use std::{
    path::PathBuf,
    sync::mpsc,
    time::Duration,
};

struct EditorWindow {
    title: String,
    /// An unsaved-changes sheet that is up.
    closing: Option<mpsc::Receiver<host::CloseChoice>>,
    /// Set once the person chose to close without saving.
    allow_close: bool,
    view: Option<host::WebView>,
    server: Result<craft_apps::AssetServer, String>,
    root: Option<PathBuf>,
    document: Option<PathBuf>,
    failure: Option<String>,
}

impl EditorWindow {
    /// Closing the window with unsaved changes asks first: save, close without saving, or cancel.
    fn guard_unsaved(&mut self, ctx: &Context) {
        let Some(view) = &self.view else { return };
        if let Some(choice) = self.closing.as_ref().and_then(|receiver| receiver.try_recv().ok()) {
            self.closing = None;
            match choice {
                host::CloseChoice::Discard => {
                    self.allow_close = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                host::CloseChoice::Save => view.request_save(),
                host::CloseChoice::Cancel => {}
            }
        }
        if self.allow_close || !ctx.input(|input| input.viewport().close_requested()) || !view.dirty() {
            return;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        if self.closing.is_none() {
            let (sender, receiver) = mpsc::channel();
            if view.confirm_close(&self.title, 1, move |choice| { let _ = sender.send(choice); }) {
                self.closing = Some(receiver);
            }
        }
    }
}

impl eframe::App for EditorWindow {
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        self.guard_unsaved(ctx);
        egui::CentralPanel::default().show(ctx, |ui| {
            let server = match &self.server {
                Ok(server) => server,
                Err(error) => {
                    ui.label(error);
                    return;
                }
            };
            if self.view.is_none() {
                self.view = host::WebView::new(frame, &server.url(), false, Some(1));
            }
            if let Some(view) = &self.view {
                view.set_folder(self.root.as_deref());
                if let Some(path) = self.document.take() {
                    let name = path.file_name().unwrap_or_default();
                    self.failure = view.open_document(&path, name).err();
                }
                if let Some(error) = &self.failure {
                    ui.label(error);
                }
                if let Some(error) = view.error() {
                    ui.horizontal(|ui| {
                        ui.label(error);
                        if ui.button("Yeniden yükle").clicked() {
                            view.action(1);
                        }
                    });
                }
                view.place(Some(ui.available_rect_before_wrap()), ctx.zoom_factor());
            } else {
                ui.label("Editör görünümü açılamadı.");
            }
            ctx.request_repaint_after(Duration::from_millis(250));
        });
    }
}

pub fn run(id: &str, document: Option<PathBuf>) -> eframe::Result {
    let app = craft_apps::installed().into_iter().find(|(app, _)| app.id == id);
    let title = app.as_ref().map(|(app, _)| app.title.clone()).unwrap_or_else(|| "Craft editörü".into());
    let server = app
        .ok_or_else(|| "Editör dosyaları bulunamadı.".to_owned())
        .and_then(|(app, path)| craft_apps::AssetServer::start(&path, 0, craft_apps::serves_system_fonts(&app.id))
            .map_err(|err| err.to_string()));
    let root = std::env::var_os(host::PROJECT_ROOT).map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1120.0, 760.0])
            .with_min_inner_size([680.0, 500.0]),
        ..Default::default()
    };
    let window_title = title.clone();
    eframe::run_native(&title, options, Box::new(move |cc| {
        design::configure(&cc.egui_ctx);
        Ok(Box::new(EditorWindow { title: window_title, closing: None, allow_close: false, view: None, server, root, document, failure: None }))
    }))
}
