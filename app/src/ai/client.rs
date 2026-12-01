use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use url::{Host, Url};

const JSON_LIMIT: u64 = 48 * 1024 * 1024;
const FILE_LIMIT: u64 = 256 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Chat,
    Image,
    Audio,
    Video,
    Model3d,
}

impl Mode {
    pub fn media_index(self) -> usize {
        match self {
            Self::Image => 0,
            Self::Audio => 1,
            Self::Video => 2,
            Self::Model3d => 3,
            Self::Chat => unreachable!("chat does not use a workflow"),
        }
    }

    fn accepts(self, ext: &str) -> bool {
        match self {
            Self::Image => matches!(ext, "png" | "jpg" | "jpeg" | "webp" | "gif"),
            Self::Audio => matches!(ext, "mp3" | "wav" | "flac" | "ogg" | "opus" | "m4a"),
            Self::Video => matches!(ext, "mp4" | "webm" | "mov" | "gif" | "mkv"),
            Self::Model3d => matches!(
                ext,
                "glb" | "gltf" | "obj" | "ply" | "stl" | "mtl" | "png" | "jpg" | "jpeg" | "webp"
            ),
            Self::Chat => false,
        }
    }
}

#[derive(Clone, Serialize)]
pub(super) struct Message {
    pub role: &'static str,
    pub content: String,
}

#[derive(Clone, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum StudioAction {
    ListProjectFiles,
    OpenTool { app: String },
    OpenProjectFile { path: String, app: String },
}

impl StudioAction {
    pub(crate) fn description(&self) -> String {
        match self {
            Self::ListProjectFiles => "Proje kökündeki dosyaları listele".into(),
            Self::OpenTool { app } => format!("{app} uygulamasını aç"),
            Self::OpenProjectFile { path, app } => format!("{path} dosyasını {app} ile aç"),
        }
    }
}

pub(super) struct Reply {
    pub text: String,
    pub action: Option<StudioAction>,
}

pub(super) struct ComfyStatus {
    pub version: Option<String>,
    pub device: Option<String>,
    pub running: usize,
    pub queued: usize,
}

pub(super) struct Server {
    base: Url,
    key: Option<String>,
}

impl Server {
    pub fn new(base: &str, key: String) -> Result<Self, String> {
        let base = Url::parse(base.trim()).map_err(|_| "Geçerli bir sunucu adresi gir.")?;
        let loopback = match base.host() {
            Some(Host::Domain(name)) => name.eq_ignore_ascii_case("localhost"),
            Some(Host::Ipv4(ip)) => ip.is_loopback(),
            Some(Host::Ipv6(ip)) => ip.is_loopback(),
            None => false,
        };
        if !(base.scheme() == "https" && base.host().is_some()
            || base.scheme() == "http" && loopback)
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
        {
            return Err(
                "Yerel HTTP veya HTTPS kullan. Adrese kullanıcı bilgisi, sorgu veya parça ekleme."
                    .into(),
            );
        }
        let key = key.trim();
        if !key
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && byte != b'"' && byte != b'\\')
        {
            return Err("API anahtarı beklenmeyen karakter içeriyor.".into());
        }
        Ok(Self {
            base,
            key: (!key.is_empty()).then(|| key.to_owned()),
        })
    }

    fn route(&self, segments: &[&str]) -> Url {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .expect("HTTP URL")
            .pop_if_empty()
            .extend(segments);
        url
    }

    fn call(
        &self,
        url: &Url,
        body: Option<Value>,
        limit: u64,
        timeout: u32,
    ) -> Result<tempfile::NamedTempFile, String> {
        let data = body
            .map(|body| {
                let mut file = tempfile::NamedTempFile::new().map_err(io_error)?;
                serde_json::to_writer(&mut file, &body).map_err(|err| err.to_string())?;
                Ok::<_, String>(file)
            })
            .transpose()?;
        let output = tempfile::NamedTempFile::new().map_err(io_error)?;
        let mut command = Command::new("/usr/bin/curl");
        command
            .args([
                "--disable",
                "--silent",
                "--show-error",
                "--globoff",
                "--proto",
                "=http,https",
                "--connect-timeout",
                "8",
                "--max-time",
                &timeout.to_string(),
                "--max-filesize",
                &limit.to_string(),
                "--write-out",
                "%{http_code}",
                "--output",
            ])
            .arg(output.path())
            .args(["--url", url.as_str(), "--config", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env_remove("SSLKEYLOGFILE");
        let loopback = match url.host() {
            Some(Host::Domain(name)) => name.eq_ignore_ascii_case("localhost"),
            Some(Host::Ipv4(ip)) => ip.is_loopback(),
            Some(Host::Ipv6(ip)) => ip.is_loopback(),
            None => false,
        };
        if loopback {
            command.args(["--noproxy", "*"]);
        }
        if let Some(data) = &data {
            let mut arg = std::ffi::OsString::from("@");
            arg.push(data.path());
            command
                .args([
                    "--header",
                    "Content-Type: application/json",
                    "--data-binary",
                ])
                .arg(arg);
        }
        let mut child = command.spawn().map_err(io_error)?;
        if let Some(mut stdin) = child.stdin.take() {
            if let Some(key) = &self.key {
                let _ = writeln!(stdin, "header = \"Authorization: Bearer {key}\"");
            }
        }
        let result = child.wait_with_output().map_err(io_error)?;
        if !result.status.success() {
            return Err(format!(
                "Sunucuyla iletişim kurulamadı (curl {}).",
                result.status.code().unwrap_or(-1)
            ));
        }
        let status = std::str::from_utf8(&result.stdout).unwrap_or("");
        if !status.starts_with('2') {
            return Err(format!(
                "Sunucu HTTP {status} döndürdü. Modeli, adresi ve erişim anahtarını kontrol et."
            ));
        }
        Ok(output)
    }

    fn json(&self, segments: &[&str], body: Option<Value>, timeout: u32) -> Result<Value, String> {
        let output = self.call(&self.route(segments), body, JSON_LIMIT, timeout)?;
        serde_json::from_reader(output.as_file())
            .map_err(|_| "Sunucu geçerli API JSON yanıtı vermedi.".into())
    }

    pub fn comfy_status(&self) -> Result<ComfyStatus, String> {
        let stats = self.json(&["system_stats"], None, 10)?;
        let queue = self.json(&["queue"], None, 10)?;
        if !stats["system"].is_object()
            || !queue["queue_running"].is_array()
            || !queue["queue_pending"].is_array()
        {
            return Err("Adres geçerli bir ComfyUI sistem ve kuyruk yanıtı vermedi.".into());
        }
        Ok(ComfyStatus {
            version: stats["system"]["comfyui_version"]
                .as_str()
                .map(str::to_owned),
            device: stats["devices"][0]["name"].as_str().map(str::to_owned),
            running: queue["queue_running"].as_array().map_or(0, Vec::len),
            queued: queue["queue_pending"].as_array().map_or(0, Vec::len),
        })
    }

    pub fn models(&self) -> Result<Vec<String>, String> {
        let body = self.json(&["models"], None, 20)?;
        let rows = body["data"]
            .as_array()
            .ok_or("Sunucu model listesi döndürmedi.")?;
        let mut models: Vec<_> = rows
            .iter()
            .filter_map(|item| item["id"].as_str().map(str::to_owned))
            .collect();
        models.sort();
        models.dedup();
        Ok(models)
    }

    pub fn chat(&self, model: &str, messages: &[Message], tools: bool) -> Result<Reply, String> {
        let mut body = json!({"model":model, "messages":messages, "stream":false});
        if tools {
            body["tools"] = json!([
                {"type":"function","function":{"name":"studio_action","description":"Propose one StudioCraft action for user approval. Use paths relative to the project and exact tool names. This cannot control editor internals.",
                "parameters":{"type":"object","properties":{
                    "action":{"type":"string","enum":["list_project_files","open_tool","open_project_file"]},
                    "app":{"type":"string","description":"Use only for open_tool or open_project_file"},
                    "path":{"type":"string","description":"Use only for open_project_file"}
                },"required":["action"],"additionalProperties":false}}}
            ]);
        }
        let response = self.json(&["chat", "completions"], Some(body), 180)?;
        let message = &response["choices"][0]["message"];
        let text = message["content"].as_str().unwrap_or("").to_owned();
        let action = if tools { parse_action(message) } else { None };
        if text.is_empty() && action.is_none() {
            return Err(if message["tool_calls"].is_array() {
                "Model desteklenen bir StudioCraft işlemi önermedi."
            } else {
                "Model metin yanıtı döndürmedi."
            }
            .into());
        }
        Ok(Reply { text, action })
    }

    pub fn direct_media(
        &self,
        mode: Mode,
        model: &str,
        prompt: &str,
        voice: &str,
        directory: &Path,
    ) -> Result<Vec<PathBuf>, String> {
        let (prefix, extension, output) = match mode {
            Mode::Image => {
                let body = self.json(
                    &["images", "generations"],
                    Some(json!({"model":model,"prompt":prompt,"n":1,"size":"1024x1024"})),
                    300,
                )?;
                let b64 = body["data"][0]["b64_json"]
                    .as_str()
                    .ok_or("Görsel sağlayıcısı Base64 PNG döndürmeli (b64_json).")?;
                let bytes = STANDARD
                    .decode(b64)
                    .map_err(|_| "Görsel yanıtı çözülemedi.")?;
                if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                    return Err("Sağlayıcı PNG görüntüsü döndürmedi.".into());
                }
                let mut output = tempfile::NamedTempFile::new().map_err(io_error)?;
                output.write_all(&bytes).map_err(io_error)?;
                ("gorsel", "png", output)
            }
            Mode::Audio => {
                let output = self.call(
                    &self.route(&["audio", "speech"]),
                    Some(
                        json!({"model":model,"input":prompt,"voice":voice,"response_format":"mp3"}),
                    ),
                    FILE_LIMIT,
                    300,
                )?;
                let mut header = [0; 3];
                output
                    .as_file()
                    .read_exact(&mut header)
                    .map_err(|_| "Ses yanıtı boş.")?;
                if &header != b"ID3" && !(header[0] == 0xff && (header[1] & 0xe0) == 0xe0) {
                    return Err("Sağlayıcı MP3 sesi döndürmedi.".into());
                }
                ("ses", "mp3", output)
            }
            _ => return Err("Video ve 3B üretimi için ComfyUI seç.".into()),
        };
        save_files(directory, vec![(format!("{prefix}.{extension}"), output)])
    }

    pub fn comfy(
        &self,
        mode: Mode,
        template: &str,
        prompt: &str,
        directory: &Path,
        cancel: &AtomicBool,
    ) -> Result<Vec<PathBuf>, String> {
        self.comfy_with_interval(
            mode,
            template,
            prompt,
            directory,
            cancel,
            Duration::from_secs(3),
        )
    }

    fn comfy_with_interval(
        &self,
        mode: Mode,
        template: &str,
        prompt: &str,
        directory: &Path,
        cancel: &AtomicBool,
        interval: Duration,
    ) -> Result<Vec<PathBuf>, String> {
        let workflow = workflow(template, prompt)?;
        if cancel.load(Ordering::Relaxed) {
            return Err("Bekleme durduruldu.".into());
        }
        let result = self.json(&["prompt"], Some(json!({"prompt":workflow})), 30)?;
        let id = result["prompt_id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or("ComfyUI iş kimliği döndürmedi.")?;
        let start = Instant::now();
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("Bekleme durduruldu. Sunucudaki iş kendi kuyruğunda kalabilir.".into());
            }
            if start.elapsed() >= Duration::from_secs(20 * 60) {
                return Err(format!("ComfyUI işi zaman aşımına uğradı. İş kimliği {id}"));
            }
            let history = self.json(&["history", id], None, 20)?;
            let entry = &history[id];
            let status = entry["status"]["status_str"].as_str();
            if status == Some("error") {
                return Err(format!("ComfyUI iş akışı başarısız oldu. İş kimliği {id}"));
            }
            if entry["status"]["completed"].as_bool() == Some(true) || status == Some("success") {
                let mut seen = HashSet::new();
                let mut assets = vec![];
                collect_outputs(&entry["outputs"], mode, &mut seen, &mut assets);
                if assets.is_empty() {
                    return Err(
                        "Seçilen türde çıktı yok. İş akışına dosya kaydeden bir çıktı düğümü ekle."
                            .into(),
                    );
                }
                if assets.len() > 24 {
                    return Err("İş akışı 24 dosyadan fazla çıktı üretti.".into());
                }
                let mut downloads = Vec::with_capacity(assets.len());
                let mut available = FILE_LIMIT;
                for (filename, subfolder, kind) in assets {
                    if cancel.load(Ordering::Relaxed) {
                        return Err("Bekleme durduruldu.".into());
                    }
                    if available == 0 {
                        return Err("Toplam çıktı 256 MB sınırını aştı.".into());
                    }
                    let mut url = self.route(&["view"]);
                    url.query_pairs_mut()
                        .append_pair("filename", &filename)
                        .append_pair("subfolder", &subfolder)
                        .append_pair("type", &kind);
                    let file = self.call(&url, None, available, 180)?;
                    let size = file.as_file().metadata().map_err(io_error)?.len();
                    if size == 0 || size > available {
                        return Err("ComfyUI boş çıktı gönderdi veya çıktı sınırı aşıldı.".into());
                    }
                    available -= size;
                    downloads.push((filename, file));
                }
                return save_files(directory, downloads);
            }
            thread::sleep(interval);
        }
    }
}

fn parse_action(message: &Value) -> Option<StudioAction> {
    let calls = message["tool_calls"].as_array()?;
    let [call] = calls.as_slice() else {
        return None;
    };
    if call["function"]["name"].as_str()? != "studio_action" {
        return None;
    }
    let action: StudioAction =
        serde_json::from_str(call["function"]["arguments"].as_str()?).ok()?;
    let size = match &action {
        StudioAction::ListProjectFiles => 0,
        StudioAction::OpenTool { app } => app.len(),
        StudioAction::OpenProjectFile { path, app } => path.len() + app.len(),
    };
    (size <= 1024).then_some(action)
}

fn workflow(template: &str, prompt: &str) -> Result<Value, String> {
    fn fill(value: &mut Value, prompt: &str) -> usize {
        match value {
            Value::String(value) if value.contains("{{prompt}}") => {
                *value = value.replace("{{prompt}}", prompt);
                1
            }
            Value::Object(values) => values.values_mut().map(|v| fill(v, prompt)).sum(),
            Value::Array(values) => values.iter_mut().map(|v| fill(v, prompt)).sum(),
            _ => 0,
        }
    }
    let mut workflow: Value =
        serde_json::from_str(template).map_err(|_| "İş akışı geçerli JSON olmalı.")?;
    if workflow.get("prompt").is_some_and(Value::is_object) {
        workflow = workflow["prompt"].take();
    }
    let nodes = workflow
        .as_object_mut()
        .filter(|nodes| !nodes.is_empty())
        .ok_or("ComfyUI API iş akışı dosyası seç.")?;
    if !nodes
        .values()
        .all(|node| node["class_type"].is_string() && node["inputs"].is_object())
    {
        return Err("ComfyUI iş akışını API biçiminde dışa aktar.".into());
    }
    let count: usize = nodes
        .values_mut()
        .map(|node| fill(&mut node["inputs"], prompt))
        .sum();
    if count == 0 {
        let positive: HashSet<_> = nodes
            .values()
            .filter_map(|node| node["inputs"]["positive"].as_array()?.first()?.as_str())
            .filter(|id| {
                nodes
                    .get(*id)
                    .is_some_and(|node| node["inputs"]["text"].is_string())
            })
            .collect();
        let mut labelled = nodes
            .iter()
            .filter(|(_, node)| {
                node["inputs"]["text"].is_string()
                    && node["_meta"]["title"].as_str().is_some_and(|title| {
                        title.eq_ignore_ascii_case("positive")
                            || title.eq_ignore_ascii_case("positive prompt")
                    })
            })
            .map(|(id, _)| id.as_str());
        let by_title = labelled.next().filter(|_| labelled.next().is_none());
        let by_link = (positive.len() == 1).then(|| *positive.iter().next().unwrap());
        let id = by_title.or(by_link).ok_or("Tek bir pozitif istem girişi bulunamadı. İstediğin metin alanına {{prompt}} yer tutucusunu ekle.")?.to_owned();
        nodes.get_mut(&id).expect("positive node")["inputs"]["text"] = json!(prompt);
    }
    Ok(workflow)
}

fn collect_outputs(
    value: &Value,
    mode: Mode,
    seen: &mut HashSet<(String, String, String)>,
    assets: &mut Vec<(String, String, String)>,
) {
    if let Some(filename) = value["filename"].as_str() {
        let ext = Path::new(filename)
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let kind = value["type"].as_str().unwrap_or("output");
        if !matches!(kind, "output" | "temp") || !mode.accepts(&ext) {
            return;
        }
        if filename.is_empty()
            || filename.starts_with('.')
            || filename.len() > 160
            || filename.contains(['/', '\\', ':'])
            || filename.chars().any(char::is_control)
        {
            return;
        }
        let subfolder = value["subfolder"].as_str().unwrap_or("");
        if subfolder.len() > 512
            || subfolder.contains(['\\', ':'])
            || subfolder.chars().any(char::is_control)
            || !Path::new(subfolder)
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_)))
        {
            return;
        }
        let item = (filename.to_owned(), subfolder.to_owned(), kind.to_owned());
        if seen.insert(item.clone()) {
            assets.push(item);
        }
        return;
    }
    match value {
        Value::Array(items) => items
            .iter()
            .for_each(|item| collect_outputs(item, mode, seen, assets)),
        Value::Object(items) => items
            .values()
            .for_each(|item| collect_outputs(item, mode, seen, assets)),
        _ => (),
    }
}

fn save_files(
    root: &Path,
    files: Vec<(String, tempfile::NamedTempFile)>,
) -> Result<Vec<PathBuf>, String> {
    // Discard the temporary output directory if any file cannot be written.
    let output = tempfile::Builder::new()
        .prefix("ai-")
        .tempdir_in(root)
        .map_err(io_error)?;
    for (name, file) in &files {
        let path = output.path().join(name);
        let mut destination = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(path)
            .map_err(io_error)?;
        let mut source = fs::File::open(file.path()).map_err(io_error)?;
        io::copy(&mut source, &mut destination).map_err(io_error)?;
    }
    let folder = output.keep();
    Ok(files
        .into_iter()
        .map(|(name, _)| folder.join(name))
        .collect())
}

fn io_error(error: io::Error) -> String {
    error.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_http::{Response, Server as HttpServer};

    fn mock<R: Send + 'static>(
        callback: impl FnOnce(HttpServer) -> R + Send + 'static,
    ) -> (String, thread::JoinHandle<R>) {
        let server = HttpServer::http("127.0.0.1:0").unwrap();
        let addr = server.server_addr().to_ip().unwrap();
        let worker = thread::spawn(move || callback(server));
        (format!("http://{addr}"), worker)
    }

    #[test]
    fn reads_compatible_chat_tool_calls_without_executing_them() {
        let (url, worker) = mock(|server| {
            let mut request = server
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap();
            assert_eq!(request.url(), "/v1/chat/completions");
            assert!(request.headers().iter().any(|header| {
                header.field.equiv("Authorization") && header.value.as_str() == "Bearer test-key"
            }));
            let body: Value = serde_json::from_reader(request.as_reader()).unwrap();
            assert_eq!(body["model"], "test-model");
            assert_eq!(body["tools"][0]["function"]["name"], "studio_action");
            let response = json!({"choices":[{"message":{"content":"","tool_calls":[{
                "function":{"name":"studio_action", "arguments":r#"{"action":"open_tool","app":"VectorCraft"}"#}
            }]}}]});
            request
                .respond(Response::from_string(response.to_string()))
                .unwrap();
        });
        let result = Server::new(&format!("{url}/v1"), "test-key".into())
            .unwrap()
            .chat(
                "test-model",
                &[Message {
                    role: "user",
                    content: "VectorCraft'ı aç".into(),
                }],
                true,
            )
            .unwrap();
        assert!(
            matches!(result.action, Some(StudioAction::OpenTool { app }) if app == "VectorCraft")
        );
        worker.join().unwrap();
    }

    #[test]
    fn generates_and_saves_comfy_video_in_the_selected_project() {
        let (url, worker) = mock(|server| {
            let mut request = server
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap();
            assert_eq!(request.url(), "/prompt");
            let body: Value = serde_json::from_reader(request.as_reader()).unwrap();
            assert_eq!(body["prompt"]["1"]["inputs"]["text"], "Sahne \"A\"");
            request
                .respond(Response::from_string(r#"{"prompt_id":"job-1"}"#))
                .unwrap();
            let request = server
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap();
            assert_eq!(request.url(), "/history/job-1");
            request.respond(Response::from_string(r#"{"job-1":{"status":{"completed":true,"status_str":"success"},"outputs":{"2":{"gifs":[{"filename":"render.mp4","subfolder":"work/scene","type":"output"}]}}}}"#)).unwrap();
            let request = server
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap();
            assert_eq!(
                request.url(),
                "/view?filename=render.mp4&subfolder=work%2Fscene&type=output"
            );
            request
                .respond(Response::from_data(b"fake video bytes".to_vec()))
                .unwrap();
        });
        let root = tempfile::tempdir().unwrap();
        let paths = Server::new(&url, String::new())
            .unwrap()
            .comfy_with_interval(
                Mode::Video,
                r#"{"1":{"class_type":"Text","inputs":{"text":"{{prompt}}"}}}"#,
                "Sahne \"A\"",
                root.path(),
                &AtomicBool::new(false),
                Duration::ZERO,
            )
            .unwrap();
        assert!(paths[0].starts_with(root.path()));
        assert_eq!(fs::read(&paths[0]).unwrap(), b"fake video bytes");
        worker.join().unwrap();
    }

    #[test]
    fn finds_3d_outputs_and_rejects_unsafe_paths() {
        let outputs = json!({"2":{"3d":[
            {"filename":"mesh.glb","subfolder":"models","type":"output"},
            {"filename":"mesh.glb","subfolder":"models","type":"output"},
            {"filename":"bad.glb","subfolder":"../hidden","type":"output"},
            {"filename":"upload.glb","type":"input"}
        ]}});
        let mut assets = Vec::new();
        collect_outputs(&outputs, Mode::Model3d, &mut HashSet::new(), &mut assets);
        assert_eq!(
            assets,
            [("mesh.glb".into(), "models".into(), "output".into())]
        );
    }

    #[test]
    fn imports_positive_prompt_without_editing_the_workflow() {
        let template = r#"{
            "6":{"class_type":"CLIPTextEncode","inputs":{"text":"old"}},
            "7":{"class_type":"CLIPTextEncode","inputs":{"text":"negative"}},
            "8":{"class_type":"KSampler","inputs":{"positive":["6",0],"negative":["7",0]}}
        }"#;
        let result = workflow(template, "new").unwrap();
        assert_eq!(result["6"]["inputs"]["text"], "new");
        assert_eq!(result["7"]["inputs"]["text"], "negative");
    }

    #[test]
    fn reads_comfy_system_and_queue_status() {
        let (url, worker) = mock(|server| {
            let stats = server
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap();
            assert_eq!(stats.url(), "/system_stats");
            stats
                .respond(Response::from_string(
                    r#"{"system":{"comfyui_version":"mock"},"devices":[{"name":"test GPU"}]}"#,
                ))
                .unwrap();
            let queue = server
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap();
            assert_eq!(queue.url(), "/queue");
            queue
                .respond(Response::from_string(
                    r#"{"queue_running":[[1]],"queue_pending":[[2],[3]]}"#,
                ))
                .unwrap();
        });
        let status = Server::new(&url, String::new())
            .unwrap()
            .comfy_status()
            .unwrap();
        assert_eq!(status.version.as_deref(), Some("mock"));
        assert_eq!(status.device.as_deref(), Some("test GPU"));
        assert_eq!((status.running, status.queued), (1, 2));
        worker.join().unwrap();
    }

    #[test]
    fn validates_endpoint_and_action_inputs() {
        assert!(Server::new("http://example.org/v1", String::new()).is_err());
        assert!(Server::new("https://user@example.org/v1", String::new()).is_err());
        assert!(Server::new("https://example.org/v1", "line\nfeed".into()).is_err());
        assert!(Server::new("http://[::1]:11434/v1", String::new()).is_ok());
        assert!(
            parse_action(&json!({"tool_calls":[{"function":{"name":"studio_action",
            "arguments":r#"{"action":"open_tool","app":"Test","command":"execute"}"#}}]}))
            .is_none()
        );
        assert!(workflow(r#"{"nodes":[{"type":"Example"}]}"#, "hi").is_err());
    }

    #[test]
    fn saves_png_and_speech_from_compatible_endpoints() {
        let png = b"\x89PNG\r\n\x1a\nfixture";
        let (url, worker) = mock(|server| {
            let image = server
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap();
            assert_eq!(image.url(), "/v1/images/generations");
            let data = STANDARD.encode(b"\x89PNG\r\n\x1a\nfixture");
            image
                .respond(Response::from_string(
                    json!({"data":[{"b64_json":data}]}).to_string(),
                ))
                .unwrap();

            let speech = server
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap();
            assert_eq!(speech.url(), "/v1/audio/speech");
            speech
                .respond(Response::from_data(b"ID3audio".to_vec()))
                .unwrap();
        });
        let server = Server::new(&format!("{url}/v1"), String::new()).unwrap();
        let project = tempfile::tempdir().unwrap();
        let image = server
            .direct_media(Mode::Image, "fixture", "hello", "", project.path())
            .unwrap();
        let speech = server
            .direct_media(Mode::Audio, "fixture", "hello", "alloy", project.path())
            .unwrap();
        assert_eq!(fs::read(&image[0]).unwrap(), png);
        assert_eq!(fs::read(&speech[0]).unwrap(), b"ID3audio");
        worker.join().unwrap();
    }
}
