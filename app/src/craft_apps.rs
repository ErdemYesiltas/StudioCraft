use std::path::PathBuf;

#[cfg(target_os = "macos")]
use std::{
    fs::File,
    io,
    path::{Component, Path},
    sync::{atomic::{AtomicBool, Ordering}, Arc},
    thread,
    time::Duration,
};

use serde::Deserialize;

/// A Craft editor built from local sources rather than a pinned upstream release.
/// Its standalone Mac app carries `title` as its name and `id` as its executable.
pub struct LocalEditor {
    pub id: &'static str,
    pub title: &'static str,
    /// Fixed loopback port, so the tab keeps one origin and its browser storage across launches.
    pub port: u16,
    /// Its asset server also lists the Mac's installed fonts at `__system-fonts/` (see `system_fonts`).
    pub system_fonts: bool,
}

pub const LOCAL_EDITORS: &[LocalEditor] = &[
    LocalEditor { id: "spine-studio", title: "Spine Studio", port: 48376, system_fonts: false },
    LocalEditor { id: "bitmapfontcraft", title: "BitmapFontCraft", port: 48377, system_fonts: true },
    LocalEditor { id: "translationcraft", title: "TranslationCraft", port: 48378, system_fonts: false },
];

/// Whether the Craft app with this id may read the installed fonts.
pub fn serves_system_fonts(id: &str) -> bool {
    local_editor(id).is_some_and(|editor| editor.system_fonts)
}

pub fn local_editor(id: &str) -> Option<&'static LocalEditor> {
    LOCAL_EDITORS.iter().find(|editor| editor.id == id)
}

/// The local editor whose standalone Mac app has this title.
pub fn local_editor_titled(title: &str) -> Option<&'static LocalEditor> {
    LOCAL_EDITORS.iter().find(|editor| title.eq_ignore_ascii_case(editor.title))
}

#[derive(Deserialize)]
pub struct CraftApp {
    pub id: String,
    pub title: String,
    pub version: String,
}

pub fn installed() -> Vec<(CraftApp, PathBuf)> {
    if !cfg!(target_os = "macos") {
        return Vec::new();
    }
    let Some(root) = std::env::current_exe().ok().and_then(|exe| {
        let dir = exe.parent()?;
        Some(if dir.ends_with("MacOS") {
            dir.parent()?.join("Resources/CraftApps")
        } else {
            dir.parent()?.join("craft-apps")
        })
    }) else {
        return Vec::new();
    };
    let apps: Vec<CraftApp> = serde_json::from_str(include_str!("../craft-apps.json"))
        .expect("bundled Craft app catalog");
    apps.into_iter().filter_map(|app| {
        let dir = root.join(format!("{}-web-{}", app.id, app.version));
        dir.join("index.html").is_file().then_some((app, dir))
    }).collect()
}

#[cfg(target_os = "macos")]
pub struct AssetServer {
    stop: Arc<AtomicBool>,
    port: u16,
}

#[cfg(target_os = "macos")]
impl AssetServer {
    pub fn start(root: &Path, port: u16, system_fonts: bool) -> io::Result<Self> {
        let root = root.canonicalize()?;
        let server = tiny_http::Server::http(("127.0.0.1", port)).map_err(io::Error::other)?;
        let address = server.server_addr().to_ip().ok_or_else(|| io::Error::other("Loopback address unavailable"))?;
        let port = address.port();
        let host = address.to_string();
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        thread::Builder::new().name(format!("craft-assets-{port}")).spawn(move || {
            while !worker_stop.load(Ordering::Relaxed) {
                match server.recv_timeout(Duration::from_millis(100)) {
                    Ok(Some(request)) => serve(request, &root, &host, system_fonts),
                    Ok(None) => (),
                    Err(_) => break,
                }
            }
        })?;
        Ok(Self { stop, port })
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/", self.port)
    }
}

#[cfg(target_os = "macos")]
impl Drop for AssetServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(target_os = "macos")]
fn serve(request: tiny_http::Request, root: &Path, host: &str, system_fonts: bool) {
    use tiny_http::{Header, Method, Response};

    if !request.headers().iter().any(|header| header.field.equiv("Host") && header.value.as_str() == host) {
        let _ = request.respond(Response::empty(403));
        return;
    }
    if !matches!(request.method(), Method::Get | Method::Head) {
        let _ = request.respond(Response::empty(405));
        return;
    }
    if let Some(route) = request.url().split('?').next().and_then(|url| url.strip_prefix("/__system-fonts/")) {
        let route = route.to_owned();
        serve_system_font(request, &route, system_fonts);
        return;
    }
    let Some(path) = asset_path(root, request.url()) else {
        let _ = request.respond(Response::empty(404));
        return;
    };
    let Ok(file) = File::open(&path) else {
        let _ = request.respond(Response::empty(404));
        return;
    };
    let mime = match path.extension().and_then(|ext| ext.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("wasm") => "application/wasm",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("txt") => "text/plain; charset=utf-8",
        Some("png") => "image/png",
        Some("jpeg" | "jpg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("webmanifest") => "application/manifest+json",
        Some("gltf") => "model/gltf+json",
        Some("glb") => "model/gltf-binary",
        Some("svg") => "image/svg+xml",
        Some("ico") => "image/x-icon",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    };
    let response = Response::from_file(file)
        .with_header(Header::from_bytes("Content-Type", mime).unwrap())
        .with_header(Header::from_bytes("X-Content-Type-Options", "nosniff").unwrap());
    let _ = request.respond(response);
}

/// The installed fonts, read from CoreText once per process: an index of faces for the page and the
/// file behind each face id. Only files from this table are ever served, never a path from the request.
#[cfg(target_os = "macos")]
mod system_fonts {
    use std::{collections::HashMap, ffi::{c_char, CStr}, path::PathBuf, sync::OnceLock};
    use serde::Deserialize;
    use sha2::{Digest, Sha256};

    extern "C" {
        fn studio_system_fonts() -> *mut c_char;
        fn studio_string_free(value: *mut c_char);
    }

    /// Larger files (big CJK collections) are left out: parsing them in the page would stall it.
    const BIGGEST: u64 = 64 * 1024 * 1024;

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Face {
        path: String,
        family: String,
        style: String,
        postscript_name: String,
    }

    pub struct Table {
        pub index: Vec<u8>,
        pub files: HashMap<String, PathBuf>,
    }

    fn read() -> Table {
        let faces: Vec<Face> = unsafe {
            let raw = studio_system_fonts();
            if raw.is_null() {
                Vec::new()
            } else {
                let parsed = serde_json::from_slice(CStr::from_ptr(raw).to_bytes()).unwrap_or_default();
                studio_string_free(raw);
                parsed
            }
        };
        let mut files = HashMap::new();
        let mut entries = Vec::new();
        let mut seen = HashMap::<String, usize>::new();
        for face in faces {
            let path = PathBuf::from(&face.path);
            if std::fs::metadata(&path).map_or(true, |meta| !meta.is_file() || meta.len() > BIGGEST) {
                continue;
            }
            // One id per face: the file's hash plus the face's position in that file.
            let file = hex(&Sha256::digest(face.path.as_bytes())[..8]);
            let count = seen.entry(file.clone()).or_default();
            let id = format!("{file}-{count}");
            *count += 1;
            entries.push(serde_json::json!({
                "id": id, "family": face.family, "style": face.style, "postscriptName": face.postscript_name,
            }));
            files.insert(id, path);
        }
        Table { index: serde_json::to_vec(&entries).unwrap_or_else(|_| b"[]".to_vec()), files }
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    pub fn table() -> &'static Table {
        static TABLE: OnceLock<Table> = OnceLock::new();
        TABLE.get_or_init(read)
    }
}

/// `__system-fonts/index.json` lists the faces, `__system-fonts/<id>` serves one face's file.
/// Answers 404 for an app that may not read the installed fonts.
#[cfg(target_os = "macos")]
fn serve_system_font(request: tiny_http::Request, route: &str, allowed: bool) {
    use tiny_http::{Header, Method, Response};

    if !allowed {
        let _ = request.respond(Response::empty(404));
        return;
    }
    let header = |name: &str, value: &str| Header::from_bytes(name, value).unwrap();
    if route == "index.json" {
        // A HEAD only asks whether the bridge exists; don't make it wait for CoreText.
        if *request.method() == Method::Head {
            let _ = request.respond(Response::empty(200).with_header(header("Content-Type", "application/json")));
            return;
        }
        let body = system_fonts::table().index.clone();
        let _ = request.respond(Response::from_data(body)
            .with_header(header("Content-Type", "application/json"))
            .with_header(header("Cache-Control", "no-store")));
        return;
    }
    let file = system_fonts::table().files.get(route).and_then(|path| File::open(path).ok());
    match file {
        Some(file) => {
            let _ = request.respond(Response::from_file(file)
                .with_header(header("Content-Type", "application/octet-stream"))
                .with_header(header("X-Content-Type-Options", "nosniff")));
        }
        None => {
            let _ = request.respond(Response::empty(404));
        }
    }
}

#[cfg(target_os = "macos")]
fn asset_path(root: &Path, url: &str) -> Option<PathBuf> {
    let route = url.split('?').next()?.strip_prefix('/')?;
    let decoded = percent_encoding::percent_decode_str(route).decode_utf8().ok()?;
    let relative = Path::new(if decoded.is_empty() { "index.html" } else { &decoded });
    if !relative.components().all(|part| matches!(part, Component::Normal(_))) {
        return None;
    }
    let path = root.join(relative).canonicalize().ok()?;
    (path.starts_with(root) && path.is_file()).then_some(path)
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::asset_path;
    use std::{env, fs, os::unix::fs::symlink, time::SystemTime};

    #[test]
    fn serves_only_files_inside_the_craft_package() {
        let parent = env::temp_dir().join(format!(
            "studiocraft-assets-{}-{:?}",
            std::process::id(),
            SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos(),
        ));
        let root = parent.join("package");
        fs::create_dir_all(root.join("snippets")).unwrap();
        let root = root.canonicalize().unwrap();
        fs::write(root.join("index.html"), "").unwrap();
        fs::write(root.join("snippets/module.js"), "").unwrap();
        fs::write(parent.join("outside.txt"), "").unwrap();
        symlink(parent.join("outside.txt"), root.join("outside-link")).unwrap();

        assert_eq!(asset_path(&root, "/"), Some(root.join("index.html")));
        assert_eq!(asset_path(&root, "/snippets/module.js?v=1"), Some(root.join("snippets/module.js")));
        for url in ["/../outside.txt", "/%2e%2e/outside.txt", "/%2fetc/hosts", "/outside-link", "/snippets/"] {
            assert_eq!(asset_path(&root, url), None, "{url}");
        }

        fs::remove_dir_all(parent).unwrap();
    }
}

#[cfg(test)]
mod local_editor_tests {
    use super::{local_editor, local_editor_titled, LOCAL_EDITORS};

    #[test]
    fn every_local_editor_is_in_the_bundled_catalog() {
        let apps: Vec<serde_json::Value> = serde_json::from_str(include_str!("../craft-apps.json")).unwrap();
        for editor in LOCAL_EDITORS {
            assert!(
                apps.iter().any(|app| app["id"] == editor.id && app["source"] == "local" && app["title"] == editor.title),
                "{} is missing from craft-apps.json", editor.id,
            );
        }
    }

    #[test]
    fn local_editors_resolve_by_id_and_app_title() {
        assert_eq!(local_editor("bitmapfontcraft").map(|editor| editor.port), Some(48377));
        assert_eq!(local_editor_titled("bitmapfontcraft").map(|editor| editor.id), Some("bitmapfontcraft"));
        assert_eq!(local_editor_titled("Spine Studio").map(|editor| editor.id), Some("spine-studio"));
        assert!(local_editor("wordcraft").is_none());
    }
}

#[cfg(all(test, target_os = "macos"))]
mod system_font_tests {
    use super::AssetServer;
    use std::{env, fs, io::{Read, Write}, net::TcpStream};

    fn get(server: &AssetServer, path: &str) -> (u16, Vec<u8>) {
        let address = server.url().trim_start_matches("http://").trim_end_matches('/').to_owned();
        let mut stream = TcpStream::connect(&address).unwrap();
        write!(stream, "GET {path} HTTP/1.0\r\nHost: {address}\r\n\r\n").unwrap();
        let mut response = Vec::new();
        stream.read_to_end(&mut response).unwrap();
        let split = response.windows(4).position(|window| window == b"\r\n\r\n").unwrap();
        let status = std::str::from_utf8(&response[9..12]).unwrap().parse().unwrap();
        (status, response[split + 4..].to_vec())
    }

    #[test]
    fn lists_and_serves_installed_fonts_only_when_allowed() {
        let root = env::temp_dir().join(format!("studiocraft-fonts-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("index.html"), "").unwrap();

        let allowed = AssetServer::start(&root, 0, true).unwrap();
        let (status, body) = get(&allowed, "/__system-fonts/index.json");
        assert_eq!(status, 200);
        let faces: Vec<serde_json::Value> = serde_json::from_slice(&body).unwrap();
        let face = faces.first().expect("a Mac has installed fonts");
        assert!(face["family"].is_string() && face["postscriptName"].is_string());
        let (status, font) = get(&allowed, &format!("/__system-fonts/{}", face["id"].as_str().unwrap()));
        assert_eq!(status, 200);
        assert!(font.len() > 12);
        assert_eq!(get(&allowed, "/__system-fonts/..%2f..%2fetc%2fhosts").0, 404);

        let refused = AssetServer::start(&root, 0, false).unwrap();
        assert_eq!(get(&refused, "/__system-fonts/index.json").0, 404);
        fs::remove_dir_all(root).unwrap();
    }
}
