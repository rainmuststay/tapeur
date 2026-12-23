use eframe::egui::{self, Event, Key};
use serde_json::{Value, json};
use std::{
    io::{self, Read, Write},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    thread,
};

#[derive(Default)]
pub struct Chat {
    browser: Option<Browser>,
    failed: bool,
    remember: bool,
    alerts: bool,
}
struct Browser {
    child: Child,
    _profile: tempfile::TempDir,
    input: mpsc::SyncSender<Value>,
    frame: Arc<Mutex<Option<egui::ColorImage>>>,
    texture: Option<egui::TextureHandle>,
    size: [u32; 2],
    paused: bool,
}
impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn frame(reader: &mut impl Read) -> io::Result<egui::ColorImage> {
    let mut header = [0; 8];
    reader.read_exact(&mut header)?;
    let w = u32::from_le_bytes(header[..4].try_into().unwrap()) as usize;
    let h = u32::from_le_bytes(header[4..].try_into().unwrap()) as usize;
    if !(1..=2048).contains(&w) || !(1..=1440).contains(&h) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; w * h * 4];
    reader.read_exact(&mut bytes)?;
    for p in bytes.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    Ok(egui::ColorImage::from_rgba_unmultiplied([w, h], &bytes))
}
fn profile_path(id: &str) -> io::Result<std::path::PathBuf> {
    crate::social::check_id(id).map_err(|_| io::ErrorKind::InvalidInput)?;
    Ok(gtk4::glib::user_data_dir()
        .join("tapeur")
        .join("messages")
        .join(id))
}
impl Browser {
    fn start(ctx: egui::Context, account: Option<&str>) -> io::Result<Self> {
        if cfg!(test) {
            return Err(io::ErrorKind::Unsupported.into());
        }
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::Builder::new()
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir()?;
        let profile = if let Some(id) = account {
            use std::os::unix::fs::DirBuilderExt;
            let path = profile_path(id)?;
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&path)?;
            let meta = path.symlink_metadata()?;
            if !meta.is_dir() || meta.permissions().mode() & 0o077 != 0 {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            path
        } else {
            dir.path().to_owned()
        };
        let script = dir.path().join("chat.cjs");
        std::fs::write(&script, include_bytes!("chat.cjs"))?;
        let mut child = Command::new("/usr/lib/electron44/electron")
            .env_remove("ELECTRON_RUN_AS_NODE")
            .env_remove("NODE_OPTIONS")
            .arg(format!("--user-data-dir={}", profile.display()))
            .arg(script)
            .arg(if account.is_some() {
                "remember-chat"
            } else {
                "messages"
            })
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut out = child.stdout.take().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let (input, rx) = mpsc::sync_channel::<Value>(128);
        thread::spawn(move || {
            for event in rx {
                if writeln!(stdin, "{event}").is_err() {
                    break;
                }
            }
        });
        let pixels = Arc::new(Mutex::new(None));
        let latest = pixels.clone();
        thread::spawn(move || {
            while let Ok(image) = frame(&mut out) {
                *latest.lock().unwrap() = Some(image);
                ctx.request_repaint();
            }
            ctx.request_repaint();
        });
        Ok(Self {
            child,
            _profile: dir,
            input,
            frame: pixels,
            texture: None,
            size: [0, 0],
            paused: false,
        })
    }
    fn send(&self, msg: Value) {
        let _ = self.input.try_send(msg);
    }
    fn draw(&mut self, ui: &mut egui::Ui) {
        let (rect, r) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        let size = [
            rect.width().clamp(320., 2048.) as u32,
            rect.height().clamp(240., 1440.) as u32,
        ];
        if size != self.size {
            self.size = size;
            self.send(json!({"type":"resize","w":size[0],"h":size[1]}));
        }
        if let Some(image) = self.frame.lock().unwrap().take() {
            if let Some(tex) = &mut self.texture {
                tex.set(image, Default::default());
            } else {
                self.texture = Some(ui.ctx().load_texture("X Chat", image, Default::default()));
            }
        }
        let Some(tex) = &self.texture else {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Loading X…",
                egui::FontId::proportional(16.),
                crate::theme::DIM,
            );
            return;
        };
        egui::Image::from_texture(tex).paint_at(ui, rect);
        if !ui.is_enabled() || tex.resolution_vec2() != egui::vec2(size[0] as f32, size[1] as f32) {
            return;
        }
        if r.is_pointer_button_down_on() || r.clicked() {
            r.request_focus();
        }
        let focus = r.has_focus();
        let at = |pos: egui::Pos2| (pos - rect.min) / rect.size() * tex.resolution_vec2();
        ui.input(|i|for e in &i.events{
 match e {
 Event::PointerMoved(pos) if rect.contains(*pos)=>{let p=at(*pos);self.send(json!({"type":"mouseMove","x":p.x as i32,"y":p.y as i32}));}
 Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,..} if rect.contains(*pos)||(!pressed && focus)=>{let p=at(*pos);self.send(json!({"type":if *pressed{"mouseDown"}else{"mouseUp"},"x":p.x as i32,"y":p.y as i32,"button":"left","clickCount":1}));}
 Event::MouseWheel{delta,unit,..} if r.hovered()=>{let p=at(i.pointer.hover_pos().unwrap_or(rect.center()));let scale=match unit{egui::MouseWheelUnit::Point=>1.,egui::MouseWheelUnit::Line=>40.,egui::MouseWheelUnit::Page=>rect.height()};self.send(json!({"type":"mouseWheel","x":p.x as i32,"y":p.y as i32,"deltaX":delta.x*scale,"deltaY":delta.y*scale,"canScroll":true}));}
 Event::Text(s)|Event::Paste(s)|Event::Ime(egui::ImeEvent::Commit(s)) if focus && s.len()<=65536=>self.send(json!({"type":"text","text":s})),
 Event::Copy if focus=>self.send(json!({"type":"copy"})),Event::Cut if focus=>self.send(json!({"type":"cut"})),
 Event::Key{key,pressed,modifiers,..} if focus=>{
 let code=match key{Key::A if modifiers.command && *pressed=>{self.send(json!({"type":"all"}));continue},Key::Enter=>"Enter",Key::Backspace=>"Backspace",Key::Escape=>"Escape",Key::Delete=>"Delete",Key::ArrowLeft=>"Left",Key::ArrowRight=>"Right",Key::ArrowUp=>"Up",Key::ArrowDown=>"Down",Key::Home=>"Home",Key::End=>"End",_=>continue};
 let mods=if modifiers.shift{vec!["shift"]}else{vec![]};
 self.send(json!({"type":if *pressed{"keyDown"}else{"keyUp"},"keyCode":code,"modifiers":mods}));
 if *pressed && *key==Key::Enter { self.send(json!({"type":"char","keyCode":"\r","modifiers":mods})); }
 }
 _=>{}
 }
 });
    }
}
impl Chat {
    pub fn pause(&mut self, paused: bool) {
        if let Some(b) = &mut self.browser
            && b.paused != paused
        {
            b.paused = paused;
            b.send(json!({"type":if paused{"pause"}else{"resume"}}));
        }
    }
    pub fn show(&mut self, ui: &mut egui::Ui, account: Option<&crate::api::Profile>) {
        if let Some(b) = &mut self.browser
            && !matches!(b.child.try_wait(), Ok(None))
        {
            self.browser = None;
            self.failed = true;
        }
        if self.browser.is_none() && !self.failed {
            self.remember = account
                .and_then(|p| profile_path(&p.id).ok())
                .is_some_and(|p| p.is_dir());
            self.alerts = false;
            if !self.remember && account.is_some() {
                ui.heading("Messages");
                ui.label("Sign in on X once. Save this browser profile on this device for your Tapeur account?");
                if ui.button("Remember Messages on this device").clicked() {
                    self.remember = true;
                } else if !ui.button("Just this session").clicked() {
                    return;
                }
            }
            self.browser = Browser::start(
                ui.ctx().clone(),
                account.filter(|_| self.remember).map(|p| p.id.as_str()),
            )
            .ok();
            self.failed = self.browser.is_none();
        }
        if let Some(b) = &mut self.browser {
            ui.horizontal_wrapped(|ui| {
                if let Some(p) = account {
                    ui.colored_label(
                        crate::theme::DIM,
                        format!("Tapeur @{} · Check X account", p.handle),
                    );
                }
                if ui.button("Inbox").clicked() {
                    b.send(json!({"type":"inbox"}));
                }
                if ui
                    .checkbox(&mut self.alerts, "Allow desktop alerts")
                    .on_hover_text("Allow notifications from x.com for this session")
                    .changed()
                {
                    b.send(json!({"type":"alerts","enabled":self.alerts}));
                }
            });
            b.draw(ui);
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(1));
        } else {
            ui.heading("X Chat unavailable");
            ui.label("Check your connection and the Electron 44 installation.");
            if ui.button("Retry").clicked() {
                self.failed = false;
                ui.ctx().request_repaint();
            }
        }
    }
}
#[test]
fn chat_profiles_are_scoped_to_numeric_accounts() {
    assert!(profile_path("../other").is_err());
    assert_ne!(profile_path("42").unwrap(), profile_path("43").unwrap());
}
#[test]
fn bounded_browser_frames() {
    let mut data = vec![1, 0, 0, 0, 1, 0, 0, 0, 3, 2, 1, 255];
    assert_eq!(
        frame(&mut data.as_slice()).unwrap().pixels()[0],
        egui::Color32::from_rgb(1, 2, 3)
    );
    data[3] = 255;
    assert!(frame(&mut data.as_slice()).is_err());
    assert!(frame(&mut &data[..3]).is_err());
}
