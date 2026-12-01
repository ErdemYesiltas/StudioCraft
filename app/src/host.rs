use eframe::egui::Rect;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn show(target: impl AsRef<std::ffi::OsStr>) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let mut cmd = Command::new("/usr/bin/open");
    #[cfg(target_os = "linux")]
    let mut cmd = Command::new("xdg-open");
    #[cfg(target_os = "windows")]
    let mut cmd = Command::new("explorer.exe");
    cmd.arg(target.as_ref());
    finish(cmd)
}

#[cfg(target_os = "macos")]
pub const PROJECT_ROOT: &str = "STUDIOCRAFT_PROJECT_ROOT";

#[cfg(target_os = "macos")]
fn app_launch_command(app: &Path, root: Option<&Path>, document: Option<&Path>) -> Command {
    let mut command = Command::new("/usr/bin/open");
    command.arg("-a").arg(app);
    if let Some(root) = root {
        let mut environment = std::ffi::OsString::from(format!("{PROJECT_ROOT}="));
        environment.push(root);
        command.arg("--env").arg(environment);
    }
    if let Some(document) = document {
        command.arg("--").arg(document);
    }
    command
}

#[cfg(target_os = "macos")]
pub fn launch_app(app: &Path, root: Option<&Path>, document: Option<&Path>) -> Result<(), String> {
    finish(app_launch_command(app, root, document))
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn app_launch_passes_project_root_and_document_separately() {
    let command = app_launch_command(
        Path::new("/Applications/Test Editor.app"),
        Some(Path::new("/Users/Test/My Project")),
        Some(Path::new("/Users/Test/My Project/test file.png")),
    );
    assert_eq!(command.get_args().collect::<Vec<_>>(), [
        "-a", "/Applications/Test Editor.app", "--env",
        "STUDIOCRAFT_PROJECT_ROOT=/Users/Test/My Project", "--",
        "/Users/Test/My Project/test file.png",
    ]);
}

fn finish(mut command: Command) -> Result<(), String> {
    let output = command.output().map_err(|err| err.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        let error = String::from_utf8_lossy(&output.stderr);
        if error.trim().is_empty() {
            Err("Sistem açma isteğini tamamlayamadı.".into())
        } else {
            Err(error.trim().to_owned())
        }
    }
}

#[cfg(target_os = "macos")]
pub fn reveal(path: &Path) -> Result<(), String> {
    let mut command = Command::new("/usr/bin/open");
    command.arg("-R").arg(path);
    finish(command)
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use std::ffi::{c_char, c_void, CStr, CString};
    use std::os::unix::ffi::OsStrExt;
    use std::ptr::NonNull;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    extern "C" {
        fn studio_readme_new(parent: *mut c_void, html: *const c_char) -> *mut c_void;
        fn studio_web_new(parent: *mut c_void, path: *const c_char, local: bool, workspace: u64) -> *mut c_void;
        fn studio_web_open_document(handle: *mut c_void, path: *const c_char, name: *const c_char) -> *mut c_char;
        fn studio_web_folder(handle: *mut c_void, folder: *const c_char);
        fn studio_web_place(handle: *mut c_void, x: f64, y: f64, w: f64, h: f64, visible: bool);
        fn studio_web_action(handle: *mut c_void, action: i32);
        fn studio_web_error(handle: *mut c_void) -> *mut c_char;
        fn studio_web_drop(handle: *mut c_void);
        fn studio_web_dirty(handle: *mut c_void) -> bool;
        fn studio_web_request_save(handle: *mut c_void);
        fn studio_web_confirm_close(
            handle: *mut c_void,
            message: *const c_char,
            info: *const c_char,
            save: *const c_char,
            discard: *const c_char,
            cancel: *const c_char,
            context: *mut c_void,
            complete: extern "C" fn(*mut c_void, i32),
        ) -> bool;
        fn studio_pick(kind: i32, folder: *const c_char) -> *mut c_char;
        fn studio_pick_folder(
            parent: *mut c_void,
            folder: *const c_char,
            context: *mut c_void,
            complete: extern "C" fn(*mut c_void, *const c_char),
        ) -> bool;
        fn studio_string_free(value: *mut c_char);
        fn studio_app_running(path: *const c_char) -> bool;
        fn studio_trash_app(path: *const c_char) -> *mut c_char;
    }

    fn take_string(raw: *mut c_char) -> Option<String> {
        let raw = NonNull::new(raw)?;
        // The AppKit shim allocates a NUL-terminated string and owns its allocator.
        unsafe {
            let value = CStr::from_ptr(raw.as_ptr()).to_string_lossy().into_owned();
            studio_string_free(raw.as_ptr());
            Some(value)
        }
    }

    fn folder_path(folder: Option<&Path>) -> Option<CString> {
        CString::new(folder?.as_os_str().as_bytes()).ok()
    }

    pub fn pick_folder(
        frame: &eframe::Frame,
        folder: Option<&Path>,
        complete: impl FnOnce(Option<PathBuf>) + 'static,
    ) -> bool {
        type Completion = Box<dyn FnOnce(Option<PathBuf>)>;

        extern "C" fn completed(context: *mut c_void, path: *const c_char) {
            // AppKit calls back once when it has accepted the request.
            let complete = unsafe { Box::from_raw(context.cast::<Completion>()) };
            let path = if path.is_null() {
                None
            } else {
                let bytes = unsafe { CStr::from_ptr(path) }.to_bytes();
                Some(PathBuf::from(std::ffi::OsStr::from_bytes(bytes)))
            };
            complete(path);
        }

        let Ok(window) = frame.window_handle() else { return false };
        let RawWindowHandle::AppKit(view) = window.as_raw() else { return false };
        let folder = folder_path(folder);
        let complete: Completion = Box::new(complete);
        let context = Box::into_raw(Box::new(complete)).cast::<c_void>();
        let started = unsafe {
            studio_pick_folder(view.ns_view.as_ptr(),
                folder.as_ref().map_or(std::ptr::null(), |path| path.as_ptr()), context, completed)
        };
        if !started {
            drop(unsafe { Box::from_raw(context.cast::<Completion>()) });
        }
        started
    }

    pub fn app_running(path: &Path) -> bool {
        folder_path(Some(path)).is_some_and(|path| unsafe { studio_app_running(path.as_ptr()) })
    }

    pub fn trash_app(path: &Path) -> Result<(), String> {
        let path = folder_path(Some(path)).ok_or("Uygulama konumu okunamadı.")?;
        match take_string(unsafe { studio_trash_app(path.as_ptr()) }) {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    pub fn pick(kind: i32, folder: Option<&Path>) -> Option<PathBuf> {
        let folder = folder_path(folder);
        let raw = unsafe { studio_pick(kind, folder.as_ref().map_or(std::ptr::null(), |path| path.as_ptr())) };
        let raw = NonNull::new(raw)?;
        unsafe {
            let path = PathBuf::from(std::ffi::OsStr::from_bytes(CStr::from_ptr(raw.as_ptr()).to_bytes()));
            studio_string_free(raw.as_ptr());
            Some(path)
        }
    }

    pub struct WebView(NonNull<c_void>);

    impl WebView {
        pub fn readme(frame: &eframe::Frame, html: &str) -> Option<Self> {
            let RawWindowHandle::AppKit(parent) = frame.window_handle().ok()?.as_raw() else { return None; };
            let html = CString::new(html).ok()?;
            NonNull::new(unsafe { studio_readme_new(parent.ns_view.as_ptr(), html.as_ptr()) }).map(Self)
        }

        pub fn new(frame: &eframe::Frame, location: &str, local: bool, workspace: Option<u64>) -> Option<Self> {
            let RawWindowHandle::AppKit(parent) = frame.window_handle().ok()?.as_raw() else { return None; };
            let location = CString::new(location).ok()?;
            NonNull::new(unsafe {
                studio_web_new(parent.ns_view.as_ptr(), location.as_ptr(), local, workspace.unwrap_or(0))
            }).map(Self)
        }

        pub fn open_document(&self, path: &Path, name: &std::ffi::OsStr) -> Result<(), String> {
            let path = folder_path(Some(path)).ok_or("Dosya konumu okunamadı.")?;
            let name = CString::new(name.to_string_lossy().as_bytes()).map_err(|_| "Dosya adı okunamadı.")?;
            match take_string(unsafe { studio_web_open_document(self.0.as_ptr(), path.as_ptr(), name.as_ptr()) }) {
                Some(error) => Err(error),
                None => Ok(()),
            }
        }

        pub fn set_folder(&self, folder: Option<&Path>) {
            let folder = folder_path(folder);
            unsafe {
                studio_web_folder(self.0.as_ptr(), folder.as_ref().map_or(std::ptr::null(), |path| path.as_ptr()));
            }
        }

        pub fn place(&self, rect: Option<Rect>, zoom: f32) {
            let (visible, rect) = match rect {
                Some(rect) => (true, rect),
                None => (false, Rect::from_min_size(eframe::egui::Pos2::ZERO, eframe::egui::Vec2::ZERO)),
            };
            unsafe {
                studio_web_place(
                    self.0.as_ptr(),
                    f64::from(rect.min.x * zoom),
                    f64::from(rect.min.y * zoom),
                    f64::from(rect.width() * zoom),
                    f64::from(rect.height() * zoom),
                    visible,
                )
            }
        }

        pub fn action(&self, action: i32) {
            unsafe { studio_web_action(self.0.as_ptr(), action) }
        }

        pub fn error(&self) -> Option<String> {
            take_string(unsafe { studio_web_error(self.0.as_ptr()) })
        }

        /// Whether the page said it has unsaved changes.
        pub fn dirty(&self) -> bool {
            unsafe { studio_web_dirty(self.0.as_ptr()) }
        }

        /// Asks the page to save; it answers with a download and its save panel.
        pub fn request_save(&self) {
            unsafe { studio_web_request_save(self.0.as_ptr()) }
        }

        /// Shows the unsaved-changes sheet on this tab's window. False when a sheet is already up.
        pub fn confirm_close(&self, title: &str, many: usize, complete: impl FnOnce(CloseChoice) + 'static) -> bool {
            type Completion = Box<dyn FnOnce(CloseChoice)>;

            extern "C" fn completed(context: *mut c_void, choice: i32) {
                // AppKit calls back once when the sheet closes.
                let complete = unsafe { Box::from_raw(context.cast::<Completion>()) };
                complete(match choice {
                    2 => CloseChoice::Save,
                    1 => CloseChoice::Discard,
                    _ => CloseChoice::Cancel,
                });
            }

            let text = |value: String| CString::new(value).unwrap_or_default();
            let message = text(format!("“{title}” içinde kaydedilmemiş değişiklikler var."));
            let info = text(if many > 1 {
                format!("{many} sekmede kaydedilmemiş değişiklik var. Kaydetmeden kapatırsan hepsi kaybolur.")
            } else {
                "Kaydetmeden kapatırsan değişiklikler kaybolur.".to_owned()
            });
            let (save, discard, cancel) = (text("Kaydet…".into()), text("Kaydetme".into()), text("Vazgeç".into()));
            let context = Box::into_raw(Box::new(Box::new(complete) as Completion)).cast::<c_void>();
            let shown = unsafe {
                studio_web_confirm_close(self.0.as_ptr(), message.as_ptr(), info.as_ptr(), save.as_ptr(),
                    discard.as_ptr(), cancel.as_ptr(), context, completed)
            };
            if !shown {
                drop(unsafe { Box::from_raw(context.cast::<Completion>()) });
            }
            shown
        }
    }

    impl Drop for WebView {
        fn drop(&mut self) {
            unsafe { studio_web_drop(self.0.as_ptr()) }
        }
    }
}

/// What to do with a tab that has unsaved changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseChoice {
    Save,
    Discard,
    Cancel,
}

#[cfg(target_os = "macos")]
pub use mac::{app_running, pick, pick_folder, trash_app, WebView};

#[cfg(not(target_os = "macos"))]
pub struct WebView;

#[cfg(not(target_os = "macos"))]
impl WebView {
    pub fn new(_: &eframe::Frame, _: &str, _: bool, _: Option<u64>) -> Option<Self> { None }
    pub fn set_folder(&self, _: Option<&Path>) {}
    pub fn place(&self, _: Option<Rect>, _: f32) {}
    pub fn action(&self, _: i32) {}
    pub fn error(&self) -> Option<String> { None }
    pub fn dirty(&self) -> bool { false }
    pub fn request_save(&self) {}
    pub fn confirm_close(&self, _: &str, _: usize, _: impl FnOnce(CloseChoice) + 'static) -> bool { false }
}

#[cfg(not(target_os = "macos"))]
pub fn pick(_: i32, _: Option<&Path>) -> Option<PathBuf> { None }


#[cfg(not(target_os = "macos"))]
pub fn pick_folder(
    _: &eframe::Frame, _: Option<&Path>, _: impl FnOnce(Option<PathBuf>) + 'static,
) -> bool { false }
