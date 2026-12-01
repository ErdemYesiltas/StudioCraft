use super::{design::*, host::WebView, suite};
use eframe::egui::{self, Context, Ui};
use lol_html::{element, rewrite_str, RewriteStrSettings};
use std::{collections::HashMap, sync::mpsc, thread};
use url::Url;

enum Fetch {
    Loading(mpsc::Receiver<Result<Option<suite::Readme>, String>>),
    Ready(suite::Readme),
    Missing,
    Failed(String),
}

#[derive(Default)]
pub struct Readmes {
    repositories: HashMap<String, Fetch>,
    view: Option<(String, WebView)>,
}

impl Readmes {
    pub fn show(&mut self, ui: &mut Ui, frame: &eframe::Frame, repo: &str, height: f32) {
        let state = self
            .repositories
            .entry(repo.to_owned())
            .or_insert_with(|| fetch(ui.ctx(), repo));
        if let Fetch::Loading(receiver) = state {
            match receiver.try_recv() {
                Ok(Ok(Some(readme))) => *state = Fetch::Ready(readme),
                Ok(Ok(None)) => *state = Fetch::Missing,
                Ok(Err(error)) => *state = Fetch::Failed(error),
                Err(mpsc::TryRecvError::Disconnected) => {
                    *state = Fetch::Failed("README isteği tamamlanamadı.".into());
                }
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }

        let repository_url = format!("https://github.com/{repo}");
        ui.horizontal_wrapped(|ui| {
            ui.label(label(repo, 13.0, MUTE));
            let target = match &*state {
                Fetch::Ready(readme) => readme.github_url.as_str(),
                _ => &repository_url,
            };
            ui.hyperlink_to("GitHub’da aç ↗", target);
        });
        ui.separator();
        match state {
            Fetch::Loading(_) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("README GitHub’dan alınıyor…");
                });
            }
            Fetch::Missing => {
                ui.label("GitHub deposunda bir README dosyası bulunamadı.");
            }
            Fetch::Failed(error) => {
                ui.label(label(error.as_str(), 13.0, ROSE));
                if ui.add(button("Yeniden dene")).clicked() {
                    *state = fetch(ui.ctx(), repo);
                }
            }
            Fetch::Ready(readme) => {
                if self.view.as_ref().is_none_or(|(open, _)| open != repo) {
                    self.view =
                        WebView::readme(frame, &readme.html).map(|view| (repo.into(), view));
                }
                if let Some((_, view)) = &self.view {
                    if let Some(error) = view.error() {
                        ui.label(label(error, 13.0, ROSE));
                        if ui.add(button("Yeniden yükle")).clicked() {
                            self.view = None;
                        }
                        return;
                    }
                    let (rect, _) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), height),
                        egui::Sense::hover(),
                    );
                    ui.painter().rect_filled(rect, 3, SIDE);
                    view.place(Some(rect), ui.ctx().zoom_factor());
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(250));
                } else {
                    ui.label("README görünümü açılamadı.");
                }
            }
        }
    }

    pub fn hide(&self) {
        if let Some((_, view)) = &self.view {
            view.place(None, 1.0);
        }
    }

    pub fn close(&mut self) {
        self.view = None;
    }
}

fn fetch(ctx: &Context, repo: &str) -> Fetch {
    let (sender, receiver) = mpsc::channel();
    let ctx = ctx.clone();
    let repo = repo.to_owned();
    thread::spawn(move || {
        let _ = sender.send(suite::github_readme(&repo));
        ctx.request_repaint();
    });
    Fetch::Loading(receiver)
}

pub fn render_document(html: &str, github: &Url, raw: &Url) -> Result<String, String> {
    let rewrite = RewriteStrSettings::new()
        .append_element_content_handler(element!("a[href]", |el| {
            let href = el.get_attribute("href").unwrap_or_default();
            if let Some(anchor) = href.strip_prefix('#') {
                if !anchor.is_empty() && !anchor.starts_with("user-content-") {
                    el.set_attribute("href", &format!("#user-content-{anchor}"))?;
                }
            } else if let Some(link) = web_url(github, &href) {
                el.set_attribute("href", link.as_str())?;
            } else {
                el.remove_attribute("href");
            }
            el.remove_attribute("target");
            el.remove_attribute("download");
            Ok(())
        }))
        .append_element_content_handler(element!("img[src]", |el| {
            let src = el.get_attribute("src").unwrap_or_default();
            if let Some(image) = image_url(github, raw, &src) {
                el.set_attribute("src", image.as_str())?;
                el.set_attribute("loading", "lazy")?;
            } else {
                el.remove_attribute("src");
            }
            Ok(())
        }))
        .append_element_content_handler(element!("img[srcset], picture source[srcset]", |el| {
            let srcset = el.get_attribute("srcset").unwrap_or_default();
            let sources: Vec<_> = srcset
                .split(',')
                .filter_map(|src| {
                    let mut parts = src.split_ascii_whitespace();
                    let url = image_url(github, raw, parts.next()?)?;
                    Some(match parts.next() {
                        Some(size) => format!("{url} {size}"),
                        None => url.into(),
                    })
                })
                .collect();
            if sources.is_empty() {
                el.remove_attribute("srcset");
            } else {
                el.set_attribute("srcset", &sources.join(", "))?;
            }
            Ok(())
        }))
        .append_element_content_handler(element!(
            "script, iframe, object, embed, base, meta, link, form",
            |el| {
                el.remove();
                Ok(())
            }
        ));
    let body = rewrite_str(html, rewrite).map_err(|_| "GitHub README görünümü hazırlanamadı.")?;
    let styles = include_str!("../assets/readme.css");
    Ok(format!(
        r#"<!doctype html><html><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="referrer" content="no-referrer">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src https://raw.githubusercontent.com https://camo.githubusercontent.com https://user-images.githubusercontent.com https://github.com; form-action 'none'; base-uri 'none'">
<style>{styles}</style></head><body>{body}</body></html>"#
    ))
}

fn web_url(base: &Url, value: &str) -> Option<Url> {
    let url = base.join(value).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none())
    .then_some(url)
}

fn image_url(github: &Url, raw: &Url, value: &str) -> Option<Url> {
    if value.trim().is_empty() {
        return None;
    }
    let base = if value.starts_with('/') { github } else { raw };
    let url = web_url(base, value)?;
    (url.scheme() == "https"
        && url.port().is_none()
        && matches!(
            url.host_str(),
            Some(
                "raw.githubusercontent.com"
                    | "camo.githubusercontent.com"
                    | "user-images.githubusercontent.com"
                    | "github.com"
            )
        ))
    .then_some(url)
}

#[cfg(test)]
mod tests {
    use super::render_document;

    #[test]
    fn readme_preserves_tables_and_maps_images_and_anchors() {
        let repo = "https://github.com/storytold/anicraft/blob/main/README.md"
            .parse()
            .unwrap();
        let raw = "https://raw.githubusercontent.com/storytold/anicraft/main/README.md"
            .parse()
            .unwrap();
        let html = render_document(r##"<table><tr><td>Cell</td></tr></table>
<a href="#installation">Jump</a><a href="docs/help.md">Help</a>
<picture><source srcset="logo-dark.png 2x"><img src="docs/logo.png"></picture>
<a href="file:///etc/hosts">Invalid</a><img src="https://example.com/logo.png"><script>bad()</script>"##, &repo, &raw).unwrap();
        assert!(html.contains("<td>Cell</td>"));
        assert!(html.contains("href=\"#user-content-installation\""));
        assert!(html.contains("https://github.com/storytold/anicraft/blob/main/docs/help.md"));
        assert!(html
            .contains("https://raw.githubusercontent.com/storytold/anicraft/main/docs/logo.png"));
        assert!(html.contains(
            "https://raw.githubusercontent.com/storytold/anicraft/main/logo-dark.png 2x"
        ));
        for invalid in ["file://", "https://example.com", "bad()"] {
            assert!(!html.contains(invalid));
        }
    }
}
