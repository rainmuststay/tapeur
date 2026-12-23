use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
};

use eframe::egui::{
    self, Button, RichText, TextBuffer, TextEdit, Ui,
    text::{CCursor, CCursorRange},
};
use image::ImageEncoder as _;
use unicode_segmentation::UnicodeSegmentation;

use crate::{
    api::Post,
    social::{Attachment, Draft, PostKind},
    text_links, theme,
};

pub enum Action {
    Close,
    Send(Draft),
}

#[derive(Clone, Copy, PartialEq)]
enum Picker {
    None,
    Emoji,
    Gif,
    Path,
}

mod giphy;

const MEDIA_RULE: &str = "Attach up to four photos, one GIF, or one MP4 video.";

#[derive(Clone, PartialEq)]
enum PreviewKey {
    Path(PathBuf),
    #[cfg(test)]
    BuiltIn(&'static str),
    Pasted(&'static str, usize, usize),
}

struct Preview {
    key: PreviewKey,
    texture: Option<egui::TextureHandle>,
}

#[derive(Clone, Copy)]
enum Tool {
    Media,
    Clipboard,
    Emoji,
    Gif,
    File,
}

fn tool(ui: &mut Ui, icon: Tool, active: bool) -> bool {
    let label = match icon {
        Tool::Media => "Attach photo or video",
        Tool::Clipboard => "Paste image (Ctrl+V)",
        Tool::Emoji => "Emoji",
        Tool::Gif => "GIF picker",
        Tool::File => "Attach by file path",
    };
    let (rect, r) = ui.allocate_exact_size(egui::vec2(40., 40.), egui::Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    let p = ui.painter();
    let c = rect.center();
    let at = |x, y| c + egui::vec2(x, y);
    let ink = if active { theme::BG } else { theme::ACCENT };
    let stroke = egui::Stroke::new(1.7, ink);
    if active || r.hovered() || r.has_focus() {
        p.circle_filled(c, 19., if active { theme::ACCENT } else { theme::RAISED });
    }
    if r.has_focus() {
        p.circle_stroke(c, 19., egui::Stroke::new(1., theme::TEXT));
    }
    let line = |pts: &[(f32, f32)]| {
        p.add(egui::Shape::line(
            pts.iter().map(|&(x, y)| at(x, y)).collect(),
            stroke,
        ));
    };
    let outline = |w, h| {
        p.rect_stroke(
            egui::Rect::from_center_size(c, egui::vec2(w, h)),
            4,
            stroke,
            egui::StrokeKind::Inside,
        );
    };
    match icon {
        Tool::Media => {
            outline(22., 20.);
            p.circle_filled(at(-4., -4.), 1.8, ink);
            line(&[(-10., 6.), (-5., 1.), (-2., 4.), (4., -2.), (10., 4.)]);
        }
        Tool::Emoji => {
            p.circle_stroke(c, 10., stroke);
            for x in [-3.5, 3.5] {
                p.circle_filled(at(x, -2.), 1.4, ink);
            }
            line(&[(-5., 2.), (-3., 4.), (0., 5.), (3., 4.), (5., 2.)]);
        }
        Tool::Gif => {
            outline(28., 19.);
            p.text(
                c,
                egui::Align2::CENTER_CENTER,
                "GIF",
                egui::FontId::proportional(12.),
                ink,
            );
        }
        Tool::Clipboard => {
            outline(18., 21.);
            p.rect_filled(
                egui::Rect::from_center_size(at(0., -9.), egui::vec2(10., 5.)),
                2,
                ink,
            );
            line(&[(-4., 1.), (4., 1.)]);
            line(&[(0., -3.), (0., 5.)]);
        }
        Tool::File => {
            line(&[
                (-3., 1.),
                (4., -6.),
                (7., -6.),
                (7., -3.),
                (-3., 7.),
                (-7., 7.),
                (-9., 5.),
                (-9., 1.),
                (2., -10.),
                (7., -10.),
                (11., -6.),
                (11., -1.),
                (0., 10.),
            ]);
        }
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
        .clicked()
}

pub struct Composer {
    id: egui::Id,
    draft: Draft,
    target: Option<String>,
    picker: Picker,
    chooser: Option<mpsc::Receiver<Option<PathBuf>>>,
    path: String,
    gifs: giphy::Picker,
    previews: Vec<Preview>,
    warning: Option<&'static str>,
    discard: bool,
    focus_text: bool,
}

// Check the whole batch before accepting it. The upload worker checks the actual bytes.
fn preview_key(file: &Attachment) -> PreviewKey {
    match file {
        Attachment::Path(path) => PreviewKey::Path(path.clone()),
        #[cfg(test)]
        Attachment::BuiltIn(name, _) => PreviewKey::BuiltIn(name),
        Attachment::Pasted(name, bytes) => {
            PreviewKey::Pasted(name, bytes.as_ptr() as usize, bytes.len())
        }
    }
}

fn attachment_name(file: &Attachment) -> std::borrow::Cow<'_, str> {
    match file {
        Attachment::Path(path) => path.file_name().unwrap_or_default().to_string_lossy(),
        #[cfg(test)]
        Attachment::BuiltIn(name, _) => (*name).into(),
        Attachment::Pasted(name, _) => (*name).into(),
    }
}

fn preview_image(bytes: &[u8]) -> Option<egui::ColorImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 << 20);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    const EDGE: u32 = 1200;
    let image = image
        .thumbnail(EDGE.min(image.width()), EDGE.min(image.height()))
        .into_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        &image,
    ))
}

fn preview_texture(ctx: &egui::Context, file: &Attachment) -> Option<egui::TextureHandle> {
    let image = match file {
        Attachment::Path(path) => {
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if !["jpg", "jpeg", "png", "webp", "gif"].contains(&ext.as_str()) {
                return None;
            }
            let meta = std::fs::metadata(path).ok()?;
            if !meta.is_file() || meta.len() > 20_000_000 {
                return None;
            }
            preview_image(&std::fs::read(path).ok()?)?
        }
        #[cfg(test)]
        Attachment::BuiltIn(_, bytes) => preview_image(bytes)?,
        Attachment::Pasted(_, bytes) => preview_image(bytes)?,
    };
    Some(ctx.load_texture("composer attachment", image, Default::default()))
}

fn paint_cover(ui: &egui::Ui, rect: egui::Rect, texture: &egui::TextureHandle, radius: u8) {
    let source = texture.resolution_vec2();
    if source.x <= 0.0 || source.y <= 0.0 || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let source_aspect = source.x / source.y;
    let target_aspect = rect.width() / rect.height();
    let uv = if source_aspect > target_aspect {
        let margin = (1.0 - target_aspect / source_aspect) / 2.0;
        egui::Rect::from_min_max(egui::pos2(margin, 0.0), egui::pos2(1.0 - margin, 1.0))
    } else {
        let margin = (1.0 - source_aspect / target_aspect) / 2.0;
        egui::Rect::from_min_max(egui::pos2(0.0, margin), egui::pos2(1.0, 1.0 - margin))
    };
    egui::Image::from_texture(texture)
        .uv(uv)
        .fit_to_exact_size(rect.size())
        .corner_radius(radius)
        .paint_at(ui, rect);
}

fn attachment_layout(
    width: f32,
    count: usize,
    single_aspect: Option<f32>,
) -> (Vec<egui::Rect>, f32) {
    let width = width.max(0.0);
    let gap = 4.0;
    let half = ((width - gap) / 2.0).max(0.0);
    let cell = |x: f32, y: f32, w: f32, h: f32| {
        egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))
    };
    match count {
        0 => (Vec::new(), 0.0),
        1 => {
            let height = single_aspect
                .filter(|aspect| aspect.is_finite() && *aspect > 0.0)
                .map(|aspect| (width / aspect).clamp(160.0, 420.0))
                .unwrap_or(280.0);
            (vec![cell(0.0, 0.0, width, height)], height)
        }
        2 => {
            let height = 260.0;
            (
                vec![
                    cell(0.0, 0.0, half, height),
                    cell(half + gap, 0.0, half, height),
                ],
                height,
            )
        }
        3 => {
            let height = 280.0;
            let small = ((height - gap) / 2.0).max(0.0);
            (
                vec![
                    cell(0.0, 0.0, half, height),
                    cell(half + gap, 0.0, half, small),
                    cell(half + gap, small + gap, half, small),
                ],
                height,
            )
        }
        _ => {
            let height = 280.0;
            let small = ((height - gap) / 2.0).max(0.0);
            (
                vec![
                    cell(0.0, 0.0, half, small),
                    cell(half + gap, 0.0, half, small),
                    cell(0.0, small + gap, half, small),
                    cell(half + gap, small + gap, half, small),
                ],
                height,
            )
        }
    }
}

fn validate(files: &[Attachment]) -> Result<(), &'static str> {
    if files.len() > 4 {
        return Err(MEDIA_RULE);
    }
    for file in files {
        let ext = match file {
            Attachment::Path(path) => path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase(),
            #[cfg(test)]
            Attachment::BuiltIn(..) => "gif".into(),
            Attachment::Pasted(name, _) => std::path::Path::new(name)
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase(),
        };
        match ext.as_str() {
            "jpg" | "jpeg" | "png" | "webp" => (),
            "gif" | "mp4" if files.len() == 1 => (),
            "gif" | "mp4" => return Err(MEDIA_RULE),
            _ => return Err("Choose a JPEG, PNG, WebP, GIF, or MP4 file."),
        }
    }
    Ok(())
}

// Clipboard images become attachments; large screenshots fall back to JPEG under X's 5 MB cap.
fn pasted(image: &egui::ColorImage) -> Result<Attachment, &'static str> {
    let [width, height] = [image.width(), image.height()];
    if width == 0 || height == 0 || width.saturating_mul(height) > 80_000_000 {
        return Err("Pasted image is too large.");
    }
    let mut rgba = Vec::with_capacity(image.pixels().len() * 4);
    for pixel in image.pixels() {
        rgba.extend_from_slice(&pixel.to_srgba_unmultiplied());
    }
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(std::io::Cursor::new(&mut png))
        .write_image(
            &rgba,
            width as u32,
            height as u32,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|_| "Could not encode the pasted image.")?;
    if png.len() <= 5_000_000 {
        return Ok(Attachment::Pasted("pasted-image.png", png.into()));
    }
    let rgba = image::RgbaImage::from_raw(width as u32, height as u32, rgba)
        .ok_or("Pasted image is invalid.")?;
    let rgb = image::DynamicImage::ImageRgba8(rgba).to_rgb8();
    let mut jpg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::Cursor::new(&mut jpg), 85)
        .encode_image(&rgb)
        .map_err(|_| "Could not compress the pasted image.")?;
    if jpg.len() <= 5_000_000 {
        Ok(Attachment::Pasted("pasted-image.jpg", jpg.into()))
    } else {
        Err("Pasted image is over 5 MB even after compression.")
    }
}

impl Composer {
    pub fn new(kind: PostKind, target: Option<&Post>) -> Self {
        // Never reuse egui's text-edit undo history between drafts or accounts.
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self {
            id: egui::Id::unique(("composer", NEXT.fetch_add(1, Ordering::Relaxed))),
            draft: Draft {
                text: String::new(),
                kind: kind.clone(),
                files: Vec::new(),
            },
            target: target
                .map(|post| {
                    let mut text: String = post.text.graphemes(true).take(160).collect();
                    if text.len() < post.text.len() {
                        text.push('…');
                    }
                    if text.trim().is_empty() {
                        text = format!("Post {}", post.id);
                    }
                    format!("@{} · {text}", post.handle.trim_start_matches('@'))
                })
                .or_else(|| match &kind {
                    PostKind::New => None,
                    PostKind::Reply(id) | PostKind::Quote(id) => {
                        Some(format!("Original post: https://x.com/i/status/{id}"))
                    }
                }),
            picker: Picker::None,
            chooser: None,
            path: String::new(),
            gifs: giphy::Picker::default(),
            previews: Vec::new(),
            warning: None,
            discard: false,
            focus_text: true,
        }
    }

    fn attach(&mut self, files: impl IntoIterator<Item = Attachment>) {
        let previous = self.draft.files.len();
        self.draft.files.extend(files);
        self.warning = validate(&self.draft.files).err();
        if self.warning.is_some() {
            self.draft.files.truncate(previous);
        } else {
            self.picker = Picker::None;
            self.path.clear();
        }
    }

    fn choose(&mut self, ctx: &egui::Context, gif: bool) {
        let (tx, rx) = mpsc::channel();
        self.chooser = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = choose_file(gif);
            if let Ok(path) = result {
                let _ = tx.send(path);
            }
            drop(tx);
            ctx.request_repaint();
        });
    }

    fn receive_files(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.chooser {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.picker = Picker::Path;
                    self.warning = Some("File chooser unavailable. Drop a file or enter its path.");
                }
                Ok(Some(path)) => self.attach([Attachment::Path(path)]),
                Ok(None) => (),
            }
            self.chooser = None;
        }
        let dropped = ctx.input_mut(|i| std::mem::take(&mut i.raw.dropped_files));
        if !dropped.is_empty() {
            self.attach(
                dropped
                    .iter()
                    .map(|f| Attachment::Path(f.path().to_owned())),
            );
        }
    }

    fn receive_paste(&mut self, ctx: &egui::Context) {
        let images = ctx.input_mut(|input| {
            let mut images = Vec::new();
            input.events.retain(|event| {
                if let egui::Event::PasteImage(image) = event {
                    images.push(image.clone());
                    false
                } else {
                    true
                }
            });
            images
        });
        for image in images {
            match pasted(&image) {
                Ok(file) => self.attach([file]),
                Err(error) => self.warning = Some(error),
            }
        }
    }

    fn paste_clipboard(&mut self) {
        let Some(image) = arboard::Clipboard::new()
            .ok()
            .and_then(|mut clipboard| clipboard.get_image().ok())
        else {
            self.warning = Some("Clipboard has no image. Copy an image, then press Ctrl+V.");
            return;
        };
        if image.width == 0
            || image.height == 0
            || image.bytes.len() % 4 != 0
            || image.width.checked_mul(image.height) != Some(image.bytes.len() / 4)
        {
            self.warning = Some("Clipboard image is invalid.");
            return;
        }
        let image =
            egui::ColorImage::from_rgba_unmultiplied([image.width, image.height], &image.bytes);
        match pasted(&image) {
            Ok(file) => self.attach([file]),
            Err(error) => self.warning = Some(error),
        }
    }

    fn emoji_picker(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
            for emoji in [
                "😀",
                "😂",
                "🥰",
                "😭",
                "🥹",
                "😎",
                "🤔",
                "😴",
                "😻",
                "❤️",
                "💜",
                "👍🏽",
                "👏",
                "🙏",
                "🎉",
                "🔥",
                "✨",
                "🌙",
                "🐈",
                "🏳️‍🌈",
                "🏳️‍⚧️",
                "🇫🇷",
            ] {
                let button = egui::Frame::new()
                    .inner_margin(8)
                    .corner_radius(8)
                    .fill(theme::RAISED)
                    .show(ui, |ui| text_links::show(ui, emoji, 23.0, false))
                    .response
                    .interact(egui::Sense::click());
                button.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), emoji)
                });
                if button.hovered() || button.has_focus() {
                    ui.painter().rect_stroke(
                        button.rect,
                        8,
                        (1.0, theme::ACCENT),
                        egui::StrokeKind::Inside,
                    );
                }
                if button.clicked() {
                    let id = self.id.with("text");
                    let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                    let text = &mut self.draft.text;
                    let mut cursor = match state.cursor.char_range() {
                        Some(range) => text.delete_selected(&range),
                        None => CCursor::new(text.chars().count()),
                    };
                    text.insert_text_at(&mut cursor, emoji, usize::MAX);
                    state.cursor.set_char_range(Some(CCursorRange::one(cursor)));
                    state.store(ui.ctx(), id);
                    ui.memory_mut(|m| m.request_focus(id));
                    self.picker = Picker::None;
                }
            }
        });
    }

    pub fn with_sample_mode(mut self, sample: bool) -> Self {
        self.gifs = giphy::Picker::new(sample);
        self
    }

    fn gif_picker(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Choose GIF…").clicked() {
                self.choose(ui.ctx(), true);
            }
            ui.colored_label(theme::DIM, "Powered by GIPHY");
        });
        if let Some((file, texture)) = self.gifs.show(ui, self.id) {
            let key = preview_key(&file);
            self.attach([file]);
            if self.warning.is_none() {
                self.previews = vec![Preview {
                    key,
                    texture: Some(texture),
                }];
            }
        }
    }

    fn move_earlier(&mut self, index: usize) {
        self.draft.files.swap(index, index - 1);
        self.previews.swap(index, index - 1);
    }

    fn sync_previews(&mut self, ctx: &egui::Context) {
        let mut old = std::mem::take(&mut self.previews);
        let mut next = Vec::with_capacity(self.draft.files.len());
        for file in &self.draft.files {
            let key = preview_key(file);
            if let Some(index) = old.iter().position(|preview| preview.key == key) {
                next.push(old.swap_remove(index));
            } else {
                let texture = preview_texture(ctx, file);
                next.push(Preview { key, texture });
            }
        }
        self.previews = next;
    }

    pub fn inline(&mut self, ui: &mut Ui, busy: bool) -> Option<Draft> {
        self.focus_text = false;
        if ui.is_enabled() && !busy {
            self.receive_files(ui.ctx());
            if self.chooser.is_none() && ui.memory(|m| m.has_focus(self.id.with("text"))) {
                self.receive_paste(ui.ctx());
            }
        }
        let mut send = false;
        egui::Frame::new()
            .fill(theme::SURFACE)
            .corner_radius(12)
            .inner_margin(16)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.add_enabled_ui(!busy && self.chooser.is_none(), |ui| {
                    send = self.editor(ui, false, true);
                });
                if let Some(error) = self.warning {
                    ui.horizontal(|ui| {
                        ui.colored_label(theme::ACCENT, error);
                        if ui.button("Dismiss").clicked() {
                            self.warning = None;
                        }
                    });
                }
            });
        send.then(|| self.draft.clone())
    }

    fn editor(&mut self, ui: &mut Ui, text_only: bool, inline: bool) -> bool {
        if let Some(target) = &self.target {
            egui::Frame::new()
                .fill(theme::BG)
                .corner_radius(8)
                .inner_margin(10)
                .show(ui, |ui| text_links::show(ui, target, 15.0, false));
        }
        let prompt = match self.draft.kind {
            PostKind::New => "What's happening?",
            PostKind::Reply(_) => "Write a reply",
            PostKind::Quote(_) => "Add a comment",
        };
        let label = ui
            .horizontal(|ui| {
                let label = ui.label(RichText::new(prompt).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let count = self.draft.text.graphemes(true).count();
                    ui.label(
                        RichText::new(format!("{count} characters"))
                            .size(14.)
                            .color(theme::DIM),
                    )
                    .on_hover_text("Visible characters, not X's weighted limit");
                });
                label
            })
            .inner;
        let edit = ui
            .add(
                TextEdit::multiline(&mut self.draft.text)
                    .id(self.id.with("text"))
                    .margin(egui::Margin::symmetric(12, 10))
                    .desired_rows(if !inline && self.draft.files.is_empty() {
                        4
                    } else {
                        2
                    })
                    .desired_width((ui.available_width() - 26.).max(60.)),
            )
            .labelled_by(label.id);
        if self.focus_text && ui.is_enabled() {
            edit.request_focus();
            self.focus_text = false;
        }
        if self
            .draft
            .text
            .graphemes(true)
            .any(egui::has_emoji_presentation)
        {
            text_links::show(ui, &self.draft.text, 16.0, false);
        }
        if text_only {
            if tool(ui, Tool::Emoji, self.picker == Picker::Emoji) {
                self.picker = if self.picker == Picker::Emoji {
                    Picker::None
                } else {
                    Picker::Emoji
                };
            }
            if self.picker == Picker::Emoji {
                self.emoji_picker(ui);
            }
            ui.colored_label(theme::DIM, "Add photos, videos or GIFs on X. Only text and the original post link can transfer. The draft is included in the link.");
            return false;
        }
        self.sync_previews(ui.ctx());
        let single_aspect = (self.draft.files.len() == 1)
            .then(|| {
                self.previews
                    .first()
                    .and_then(|preview| preview.texture.as_ref())
                    .map(|texture| {
                        let size = texture.resolution_vec2();
                        size.x / size.y
                    })
            })
            .flatten();
        let (layout, height) =
            attachment_layout(ui.available_width(), self.draft.files.len(), single_aspect);
        let mut remove = None;
        let mut earlier = None;
        if height > 0.0 {
            let (area, _) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), height),
                egui::Sense::hover(),
            );
            for (index, file) in self.draft.files.iter().enumerate() {
                let Some(local) = layout.get(index) else {
                    break;
                };
                let rect = local.translate(area.min.to_vec2());
                let name = attachment_name(file);
                let radius = if layout.len() == 1 { 12 } else { 8 };
                let texture = self
                    .previews
                    .get(index)
                    .and_then(|preview| preview.texture.as_ref());
                ui.painter().rect_filled(rect, radius, theme::RAISED);
                if let Some(texture) = texture {
                    paint_cover(ui, rect, texture, radius);
                } else {
                    let hint = if name.to_ascii_lowercase().ends_with(".mp4") {
                        "Video"
                    } else {
                        "No preview"
                    };
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        hint,
                        egui::FontId::proportional(16.0),
                        theme::DIM,
                    );
                }
                let hover = ui.interact(
                    rect,
                    self.id.with(("attachment", index)),
                    egui::Sense::hover(),
                );
                hover.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Image,
                        true,
                        format!("Attachment preview: {name}"),
                    )
                });
                hover.on_hover_text(name.as_ref());

                let control = |center: egui::Pos2, symbol: &str, label: &str| {
                    let hit = egui::Rect::from_center_size(center, egui::Vec2::splat(40.));
                    let response =
                        ui.interact(hit, self.id.with((label, index)), egui::Sense::click());
                    let active = response.hovered() || response.has_focus();
                    ui.painter().circle_filled(
                        center,
                        17.,
                        if active { theme::ACCENT } else { theme::BG },
                    );
                    ui.painter().text(
                        center,
                        egui::Align2::CENTER_CENTER,
                        symbol,
                        egui::FontId::proportional(20.),
                        if active { theme::BG } else { theme::TEXT },
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Button,
                            ui.is_enabled(),
                            format!("{label}: {name}"),
                        )
                    });
                    response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(label)
                        .clicked()
                };
                if control(
                    rect.right_top() + egui::vec2(-24., 24.),
                    "×",
                    "Remove attachment",
                ) {
                    remove = Some(index);
                }
                if index > 0
                    && control(
                        rect.left_top() + egui::vec2(24., 24.),
                        "←",
                        "Move photo earlier",
                    )
                {
                    earlier = Some(index);
                }
            }
        }
        if let Some(index) = remove {
            self.draft.files.remove(index);
            self.previews.remove(index);
            self.warning = None;
        } else if let Some(index) = earlier {
            self.move_earlier(index);
        }
        let mut send = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            if tool(ui, Tool::Media, false) {
                self.choose(ui.ctx(), false);
            }
            if tool(ui, Tool::Clipboard, false) {
                self.paste_clipboard();
            }
            for (picker, icon) in [
                (Picker::Gif, Tool::Gif),
                (Picker::Emoji, Tool::Emoji),
                (Picker::Path, Tool::File),
            ] {
                let active = self.picker == picker;
                if tool(ui, icon, active) {
                    self.picker = if active { Picker::None } else { picker };
                }
            }
            if inline {
                let ready = (!self.draft.text.trim().is_empty() || !self.draft.files.is_empty())
                    && self.warning.is_none()
                    && self.chooser.is_none();
                ui.add_space((ui.available_width() - 100.).max(0.));
                send = ui
                    .add_enabled(
                        ready,
                        Button::new(RichText::new("Post").strong().color(theme::BG))
                            .fill(theme::ACCENT)
                            .corner_radius(20)
                            .min_size(egui::vec2(92., 40.)),
                    )
                    .clicked();
            }
        });
        match self.picker {
            Picker::None if inline => (),
            Picker::None => {
                let hover = ui.input(|i| !i.raw.hovered_files.is_empty());
                ui.colored_label(
                    if hover { theme::ACCENT } else { theme::DIM },
                    if self.draft.files.is_empty() {
                        "Drop up to 4 photos, a GIF or a video · Ctrl+V to paste"
                    } else {
                        "Only the preview is cropped. Attachments keep their original framing."
                    },
                );
            }
            Picker::Emoji => self.emoji_picker(ui),
            Picker::Gif => self.gif_picker(ui),
            Picker::Path => {
                ui.horizontal(|ui| {
                    let label = ui.label("File path");
                    ui.add(TextEdit::singleline(&mut self.path).id(self.id.with("path")))
                        .labelled_by(label.id);
                    if ui
                        .add_enabled(!self.path.trim().is_empty(), Button::new("Attach"))
                        .clicked()
                    {
                        self.attach([Attachment::Path(self.path.clone().into())]);
                    }
                });
            }
        }
        if self.picker != Picker::Gif {
            self.gifs.close();
        }
        if edit.changed() {
            self.discard = false;
        }
        send
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        handle: Option<&str>,
        direct: bool,
        busy: bool,
        error: Option<&str>,
    ) -> Option<Action> {
        let text_only = handle.is_none() && !direct;
        if !text_only && !busy && !self.discard {
            self.receive_files(ctx);
            if self.chooser.is_none() {
                self.receive_paste(ctx);
            }
        }
        let (title, send) = match self.draft.kind {
            PostKind::New => ("New post", "Post"),
            PostKind::Reply(_) => ("Reply", "Reply"),
            PostKind::Quote(_) => ("Quote post", "Quote"),
        };
        let mut action = None;
        let modal = egui::Modal::new(self.id)
            .frame(
                egui::Frame::new()
                    .fill(theme::SURFACE)
                    .corner_radius(16)
                    .inner_margin(20),
            )
            .show(ctx, |ui| {
                ui.set_width(580.0_f32.min(ctx.content_rect().width() - 56.0));
                ui.horizontal_wrapped(|ui| {
                    ui.heading(title);
                    if let Some(handle) = handle {
                        ui.colored_label(theme::ACCENT, format!("Posting as @{handle}"));
                    } else if direct {
                        ui.colored_label(theme::ACCENT, "Posting on X");
                    } else {
                        ui.colored_label(theme::ACCENT, "Check your account and confirm on X");
                    }
                });
                egui::ScrollArea::vertical()
                    .max_height(ctx.content_rect().height() - 210.0)
                    .show(ui, |ui| {
                        ui.add_enabled_ui(!busy && !self.discard && self.chooser.is_none(), |ui| {
                            self.editor(ui, text_only, false);
                        });
                    });
                if let Some(message) = self.warning.or(error) {
                    ui.horizontal(|ui| {
                        if self.warning.is_some() && ui.button("Dismiss").clicked() {
                            self.warning = None;
                        }
                        ui.colored_label(theme::ACCENT, message);
                    });
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if busy {
                        ui.spinner();
                        ui.label(if text_only {
                            "Opening X…"
                        } else {
                            "Sending…"
                        });
                    } else if self.discard {
                        ui.label("Discard this draft?");
                        if ui.button("Keep editing").clicked() {
                            self.discard = false;
                        }
                        if ui.button("Discard").clicked() {
                            action = Some(Action::Close);
                        }
                    } else {
                        let empty =
                            self.draft.files.is_empty() && self.draft.text.trim().is_empty();
                        if ui.button("Cancel").clicked() {
                            if empty {
                                action = Some(Action::Close);
                            } else {
                                self.discard = true;
                            }
                        }
                        if self.chooser.is_some() {
                            ui.label("Choosing a file…");
                        }
                        let ready = (text_only || !empty)
                            && handle.is_none_or(|h| !h.is_empty())
                            && self.warning.is_none()
                            && self.chooser.is_none();
                        let send = if text_only { "Continue on X" } else { send };
                        let button = Button::new(RichText::new(send).color(theme::BG).strong())
                            .fill(theme::ACCENT);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_enabled(ready, button.min_size(egui::vec2(100., 40.)))
                                .clicked()
                            {
                                action = Some(Action::Send(self.draft.clone()));
                            }
                        });
                    }
                });
            });
        if !busy && action.is_none() && modal.should_close() {
            if self.picker != Picker::None {
                self.picker = Picker::None;
            } else if self.draft.files.is_empty() && self.draft.text.is_empty() {
                return Some(Action::Close);
            } else {
                self.discard = !self.discard;
            }
        }
        action
    }
}

#[cfg(not(test))]
fn choose_file(gif: bool) -> std::io::Result<Option<PathBuf>> {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt, process::Command};
    let mut result = Command::new("/usr/bin/zenity")
        .args(["--file-selection", "--title=Attach media", if gif {
            "--file-filter=GIF | *.gif *.GIF"
        } else {
            "--file-filter=Media | *.jpg *.jpeg *.png *.webp *.gif *.mp4 *.JPG *.JPEG *.PNG *.WEBP *.GIF *.MP4"
        }]).output()?;
    if result.status.code() == Some(1) {
        return Ok(None);
    }
    if result.stdout.last() == Some(&b'\n') {
        result.stdout.pop();
    }
    if !result.status.success() || result.stdout.is_empty() {
        return Err(std::io::Error::other("No file selected"));
    }
    Ok(Some(OsString::from_vec(result.stdout).into()))
}

#[cfg(test)]
fn choose_file(_: bool) -> std::io::Result<Option<PathBuf>> {
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_batch_preserves_existing_files() {
        let mut c = Composer::new(PostKind::New, None);
        let photo = Attachment::Path("photo.JPG".into());
        let video = Attachment::Path("video.mp4".into());
        assert!(validate(std::slice::from_ref(&video)).is_ok());
        c.attach(vec![photo.clone(); 4]);
        assert_eq!(c.draft.files.len(), 4);
        c.attach([photo.clone()]);
        assert!(c.warning.is_some());
        c.draft.files.truncate(1);
        c.attach([photo, video]);
        assert_eq!(c.draft.files.len(), 1);
        c.attach([Attachment::Pasted(
            "giphy.gif",
            include_bytes!("fixtures/loop.gif")[..].into(),
        )]);
        assert!(c.warning.is_some());
        assert_eq!(c.draft.files.len(), 1);
        let pasted = std::sync::Arc::from(&include_bytes!("fixtures/photo.png")[..]);
        c.draft.files.clear();
        c.attach([Attachment::Pasted("pasted-image.png", pasted)]);
        assert!(c.warning.is_none());
        assert_eq!(c.draft.files.len(), 1);
    }

    #[test]
    fn isolated_drafts_receive_drops_only_when_editable() {
        let ctx = egui::Context::default();
        let mut c = Composer::new(PostKind::New, None);
        assert_ne!(c.id, Composer::new(PostKind::New, None).id);
        #[derive(Debug)]
        struct Drop;
        impl egui::DroppedFile for Drop {
            fn path(&self) -> &std::path::Path {
                std::path::Path::new("/cat.gif")
            }
            fn bytes(&self) -> Result<Vec<u8>, String> {
                panic!("the UI must not read dropped files")
            }
        }
        for busy in [true, false] {
            let input = egui::RawInput {
                dropped_files: vec![std::sync::Arc::new(Drop)],
                ..Default::default()
            };
            ctx.run_ui(input, |_| {
                assert!(
                    c.show(&ctx, Some("sample_self"), true, busy, None)
                        .is_none()
                )
            })
            .drop_without_applying_deltas();
            assert_eq!(c.draft.files.len(), usize::from(!busy));
        }
    }

    #[test]
    fn pasted_images_become_png_attachments() {
        let image = egui::ColorImage::new([2, 2], vec![egui::Color32::from_rgb(255, 0, 0); 4]);
        let Attachment::Pasted(name, bytes) = pasted(&image).unwrap() else {
            panic!("expected pasted attachment");
        };
        assert_eq!(name, "pasted-image.png");
        let decoded = image::load_from_memory(&bytes).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (2, 2));
        assert_eq!(decoded.to_rgba8().get_pixel(0, 0).0, [255, 0, 0, 255]);
    }

    #[test]
    fn paste_image_event_attaches_only_in_media_composer() {
        let ctx = egui::Context::default();
        let image =
            std::sync::Arc::new(egui::ColorImage::new([2, 2], vec![egui::Color32::WHITE; 4]));
        for (handle, direct) in [
            (None, true),
            (Some("sample_self"), false),
            (Some("sample_self"), true),
        ] {
            let mut c = Composer::new(PostKind::New, None);
            let input = egui::RawInput {
                events: vec![egui::Event::PasteImage(image.clone())],
                ..Default::default()
            };
            ctx.run_ui(input, |_| {
                assert!(c.show(&ctx, handle, direct, false, None).is_none());
            })
            .drop_without_applying_deltas();
            assert_eq!(c.draft.files.len(), 1);
            assert!(matches!(
                c.draft.files[0],
                Attachment::Pasted("pasted-image.png", _)
            ));
        }

        let mut web = Composer::new(PostKind::New, None);
        let input = egui::RawInput {
            events: vec![egui::Event::PasteImage(image)],
            ..Default::default()
        };
        ctx.run_ui(input, |_| {
            assert!(web.show(&ctx, None, false, false, None).is_none());
        })
        .drop_without_applying_deltas();
        assert!(web.draft.files.is_empty());
    }

    #[test]
    fn attachment_previews_decode_photos_and_gifs_once() {
        let ctx = egui::Context::default();
        let photo = include_bytes!("fixtures/photo.png");
        let decoded = preview_image(photo).unwrap();
        assert!(decoded.width() > 0 && decoded.height() > 0);
        assert!(decoded.width() <= 1200 && decoded.height() <= 1200);
        assert!(preview_image(include_bytes!("fixtures/loop.gif")).is_some());
        assert!(preview_image(b"not an image").is_none());

        let mut c = Composer::new(PostKind::New, None);
        c.attach([Attachment::Pasted(
            "pasted-image.png",
            std::sync::Arc::from(&photo[..]),
        )]);
        c.sync_previews(&ctx);
        assert_eq!(c.previews.len(), 1);
        let first = c.previews[0].texture.as_ref().unwrap().id();
        c.sync_previews(&ctx);
        assert_eq!(c.previews[0].texture.as_ref().unwrap().id(), first);
        c.draft.files.clear();
        c.sync_previews(&ctx);
        assert!(c.previews.is_empty());

        c.attach([Attachment::Path("/nonexistent/clip.mp4".into())]);
        c.sync_previews(&ctx);
        assert_eq!(c.previews.len(), 1);
        assert!(c.previews[0].texture.is_none());

        let (single, height) = attachment_layout(540.0, 1, Some(1.0));
        assert_eq!(single.len(), 1);
        assert_eq!(single[0].width(), 540.0);
        assert_eq!(height, 420.0);
        let (wide, height) = attachment_layout(540.0, 1, Some(3.0));
        assert_eq!(wide[0].height(), 180.0);
        assert_eq!(height, 180.0);
        let (grid, height) = attachment_layout(540.0, 4, None);
        assert_eq!(grid.len(), 4);
        assert_eq!(height, 280.0);
        assert!(grid.iter().all(|cell| cell.width() == 268.0));
        assert_eq!(attachment_layout(540.0, 2, None).0.len(), 2);
        assert_eq!(attachment_layout(540.0, 3, None).0.len(), 3);
    }

    #[test]
    fn moving_a_photo_keeps_preview_and_upload_order_together() {
        let ctx = egui::Context::default();
        let mut c = Composer::new(PostKind::Reply("1".into()), None);
        for color in [egui::Color32::WHITE, theme::ACCENT] {
            c.attach([pasted(&egui::ColorImage::new([1, 1], vec![color])).unwrap()]);
        }
        c.sync_previews(&ctx);
        let second = c.previews[1].texture.as_ref().unwrap().id();
        c.move_earlier(1);
        assert!(preview_key(&c.draft.files[0]) == c.previews[0].key);
        c.sync_previews(&ctx);
        assert_eq!(c.previews[0].texture.as_ref().unwrap().id(), second);
    }
}
