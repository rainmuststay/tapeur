use super::{Attachment, preview_image, theme};
use eframe::egui::{self, Button, TextEdit, Ui};
use std::{
    sync::{Arc, Mutex, Weak, mpsc},
    time::{Duration, Instant},
};
use url::Url;

const COUNT: usize = 8;
const FAILED: &str = "Could not load GIFs. Check your connection and try again.";
struct Gif {
    title: String,
    file: Attachment,
    texture: egui::TextureHandle,
}
type Event = Result<Gif, &'static str>;

#[derive(Default)]
pub(super) struct Picker {
    online: bool,
    key: Option<String>,
    query: String,
    opened: bool,
    pending: Option<(mpsc::Receiver<Event>, Arc<()>)>,
    results: Vec<Gif>,
    error: Option<&'static str>,
}
impl Picker {
    pub(super) fn new(sample: bool) -> Self {
        Self {
            online: !sample,
            key: if sample {
                None
            } else {
                std::env::var("GIPHY_API_KEY")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
            },
            ..Self::default()
        }
    }
    pub(super) fn close(&mut self) {
        if self.opened {
            self.opened = false;
            self.pending = None;
            self.query.clear();
            self.results.clear();
            self.error = None;
        }
    }
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        id: egui::Id,
    ) -> Option<(Attachment, egui::TextureHandle)> {
        let Some(key) = &self.key else {
            ui.label(if self.online {
                "Set GIPHY_API_KEY and restart Tapeur to search GIFs."
            } else {
                "Sample mode is offline. Choose a GIF from your computer."
            });
            return None;
        };
        let mut submit = !self.opened;
        ui.horizontal_wrapped(|ui| {
            let label = ui.label("Search GIFs");
            let edit = ui
                .add(
                    TextEdit::singleline(&mut self.query)
                        .id(id.with("giphy"))
                        .char_limit(50)
                        .desired_width(170.),
                )
                .labelled_by(label.id);
            let button = Button::new(if self.query.trim().is_empty() {
                "Trending"
            } else {
                "Search"
            });
            submit |= ui.add_enabled(self.pending.is_none(), button).clicked()
                || self.pending.is_none()
                    && edit.lost_focus()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if self.pending.is_some() && ui.button("Stop").clicked() {
                self.pending = None;
                self.error = Some("Loading stopped.");
            }
        });
        if submit {
            self.opened = true;
            self.error = None;
            self.results.clear();
            let (tx, rx) = mpsc::sync_channel(COUNT);
            let token = Arc::new(());
            let active = Arc::downgrade(&token);
            self.pending = Some((rx, token));
            let url = endpoint(key, self.query.trim());
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                if let Err(error) = load(url, &ctx, &tx, active) {
                    let _ = tx.send(Err(error));
                }
                drop(tx);
                ctx.request_repaint();
            });
        }
        while let Some((rx, _)) = &self.pending {
            match rx.try_recv() {
                Ok(Ok(gif)) => self.results.push(gif),
                Ok(Err(error)) => self.error = Some(error),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => self.pending = None,
            }
        }
        if let Some(error) = self.error {
            ui.colored_label(theme::ACCENT, error);
        } else if self.pending.is_some() {
            ui.label("Loading GIFs…");
        } else if self.results.is_empty() {
            ui.label("No GIFs found. Try another search.");
        }
        let mut selected = None;
        ui.horizontal_wrapped(|ui| {
            for gif in &self.results {
                let size = gif.texture.resolution_vec2();
                let fit = (108. / size.x).min(84. / size.y);
                let image =
                    egui::Image::new((gif.texture.id(), size * fit)).alt_text(gif.title.as_str());
                if ui.button(image).on_hover_text(&gif.title).clicked() {
                    selected = Some((gif.file.clone(), gif.texture.clone()));
                }
            }
        });
        selected
    }
}

fn endpoint(key: &str, query: &str) -> Url {
    let mut url = Url::parse("https://api.giphy.com/v1/gifs/trending").unwrap();
    if !query.is_empty() {
        url.set_path("/v1/gifs/search");
        url.query_pairs_mut().append_pair("q", query);
    }
    url.query_pairs_mut()
        .append_pair("api_key", key.trim())
        .append_pair("limit", &COUNT.to_string())
        .append_pair("rating", "pg");
    url
}
fn media_url(input: &str) -> Option<Url> {
    if input.len() > 4096 {
        return None;
    }
    let url = Url::parse(input).ok()?;
    (url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && matches!(
            url.host_str()?,
            "media.giphy.com"
                | "media0.giphy.com"
                | "media1.giphy.com"
                | "media2.giphy.com"
                | "media3.giphy.com"
                | "media4.giphy.com"
        )
        && url.path().ends_with(".gif"))
    .then_some(url)
}
fn get(agent: &ureq::Agent, url: Url, limit: u64) -> Result<Vec<u8>, &'static str> {
    // Transport errors may include the API key. Only show fixed messages.
    let mut response = agent.get(url.as_str()).call().map_err(|e| match e {
        ureq::Error::StatusCode(401 | 403) => "GIPHY rejected the API key.",
        ureq::Error::StatusCode(429) => "GIPHY rate limit reached. Try again later.",
        _ => FAILED,
    })?;
    if !response.status().is_success() {
        return Err(FAILED);
    }
    response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|_| FAILED)
}
fn load(
    url: Url,
    ctx: &egui::Context,
    tx: &mpsc::SyncSender<Event>,
    active: Weak<()>,
) -> Result<(), &'static str> {
    // Keep network concurrency bounded across drafts, including recently closed ones.
    static WORKER: Mutex<()> = Mutex::new(());
    let _guard = WORKER
        .try_lock()
        .map_err(|_| "Another GIF request is finishing. Try again shortly.")?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::NativeTls)
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(8)))
        .build()
        .into();
    let started = Instant::now();
    let json: serde_json::Value =
        serde_json::from_slice(&get(&agent, url, 1 << 20)?).map_err(|_| FAILED)?;
    let data = json["data"].as_array().ok_or(FAILED)?;
    let mut found = false;
    for item in data.iter().take(COUNT) {
        if active.strong_count() == 0 || started.elapsed() > Duration::from_secs(20) {
            break;
        }
        let Some(url) = item["images"]["fixed_height"]["url"]
            .as_str()
            .and_then(media_url)
        else {
            continue;
        };
        let Ok(bytes) = get(&agent, url, 2 << 20) else {
            continue;
        };
        let Some(image) = decode(&bytes) else {
            continue;
        };
        let title = item["title"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("Attach GIF")
            .chars()
            .take(120)
            .collect();
        let gif = Gif {
            title,
            file: Attachment::Pasted("giphy.gif", bytes.into()),
            texture: ctx.load_texture("GIPHY", image, Default::default()),
        };
        if tx.send(Ok(gif)).is_err() {
            break;
        }
        found = true;
        ctx.request_repaint();
    }
    if !found && !data.is_empty() {
        return Err(FAILED);
    }
    Ok(())
}
fn decode(bytes: &[u8]) -> Option<egui::ColorImage> {
    if !matches!(bytes.get(..6)?, b"GIF87a" | b"GIF89a") || bytes.last() != Some(&0x3b) {
        return None;
    }
    let width = u16::from_le_bytes(bytes.get(6..8)?.try_into().ok()?);
    let height = u16::from_le_bytes(bytes.get(8..10)?.try_into().ok()?);
    if width > 1024 || height > 512 {
        return None;
    }
    preview_image(bytes)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offline_and_query_encoding() {
        assert!(Picker::new(true).key.is_none());
        assert_eq!(endpoint("test", "").path(), "/v1/gifs/trending");
        let url = endpoint("test", "hi & bye");
        assert_eq!(url.path(), "/v1/gifs/search");
        assert_eq!(url.query_pairs().next().unwrap().1, "hi & bye");
    }
    #[test]
    fn only_giphy_media_and_real_gifs() {
        assert!(media_url("https://media1.giphy.com/media/id/200.gif?x=1").is_some());
        for url in [
            "http://media.giphy.com/a.gif",
            "https://media.giphy.com.evil.test/a.gif",
            "https://x@media.giphy.com/a.gif",
            "https://media.giphy.com:444/a.gif",
        ] {
            assert!(media_url(url).is_none());
        }
        assert!(decode(include_bytes!("../fixtures/loop.gif")).is_some());
        assert!(decode(include_bytes!("../fixtures/photo.png")).is_none());
        assert!(decode(b"GIF89a;").is_none());
    }
}
