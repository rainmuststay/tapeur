use crate::{Command, Tapeur, View, api, theme};
use eframe::egui;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Alerts {
    pub paused: bool,
    pub searching: bool,
    pending: bool,
    activity: bool,
    due: Option<Instant>,
    latest: Option<u64>,
    counts: HashMap<String, (u64, u64)>,
    unread: u64,
    banner: Option<(String, Instant)>,
}
impl Tapeur {
    pub fn check_alerts(&mut self, ctx: &egui::Context) {
        let a = &mut self.workspace.alerts;
        if self.view == View::Notifications {
            a.read();
        }
        if self.sample
            || !self.connected
            || !self.verified
            || self.workspace.active.is_some()
            || a.paused
            || a.pending
            || self.busy
        {
            return;
        }
        let Some(me) = &self.workspace.reader else {
            return;
        };
        if let Some(wait) = a.due.and_then(|t| t.checked_duration_since(Instant::now())) {
            ctx.request_repaint_after(wait);
            return;
        }
        a.pending = self
            .tx
            .send(Command::CheckAlerts(me.handle.clone(), a.activity))
            .is_ok();
    }
}
impl Alerts {
    fn read(&mut self) {
        self.unread = 0;
        self.banner = None;
    }
    pub fn finish(
        &mut self,
        handle: &str,
        activity: bool,
        result: Result<api::Page, String>,
        reading: bool,
    ) {
        self.pending = false;
        self.activity = !activity;
        let delay = if result.is_err() {
            300
        } else if !activity && self.counts.is_empty() {
            5
        } else {
            45
        };
        self.due = Some(Instant::now() + Duration::from_secs(delay));
        let Ok(page) = result else { return };
        let mut n = 0u64;
        let mut summary = String::new();
        let mut latest = self.latest.unwrap_or_default();
        let mut counts = HashMap::new();
        for post in page.posts {
            if post.reposted_by.is_some() {
                continue;
            }
            if activity {
                if !post.handle.eq_ignore_ascii_case(handle) {
                    continue;
                }
                if let Some(&(likes, reposts)) = self.counts.get(&post.id) {
                    let l = post.likes.saturating_sub(likes);
                    let r = post.reposts.saturating_sub(reposts);
                    if l > 0 || r > 0 {
                        n = n.saturating_add(l).saturating_add(r);
                        if summary.is_empty() {
                            let mut parts = Vec::new();
                            for (count, label) in [(l, "like"), (r, "repost")] {
                                if count > 0 {
                                    parts.push(format!(
                                        "{count} new {label}{}",
                                        if count == 1 { "" } else { "s" }
                                    ));
                                }
                            }
                            summary = format!(
                                "{} on your post: {}",
                                parts.join(", "),
                                post.text.chars().take(62).collect::<String>()
                            );
                        }
                    }
                }
                counts.insert(post.id, (post.likes, post.reposts));
            } else if !post.handle.eq_ignore_ascii_case(handle) {
                let reply = post
                    .reply_to
                    .as_deref()
                    .is_some_and(|h| h.eq_ignore_ascii_case(handle));
                if !reply && !crate::text_links::mentions(&post.text, handle) {
                    continue;
                }
                let Ok(id) = post.id.parse::<u64>() else {
                    continue;
                };
                if self.latest.is_some_and(|last| id > last) {
                    n += 1;
                    if id > latest {
                        summary = format!(
                            "@{} {}: {}",
                            post.handle,
                            if reply {
                                "replied to you"
                            } else {
                                "mentioned you"
                            },
                            post.text.chars().take(72).collect::<String>()
                        );
                    }
                }
                latest = latest.max(id);
            }
        }
        if activity {
            self.counts = counts;
        } else {
            self.latest = Some(latest);
        }
        if n > 0 && !reading && !self.paused {
            self.unread = self.unread.saturating_add(n);
            self.banner = Some((summary, Instant::now() + Duration::from_secs(6)));
        }
    }
    pub fn badge(&self, ui: &egui::Ui, nav: &egui::Response) {
        if self.unread == 0 {
            return;
        }
        let center = nav.rect.right_center() - egui::vec2(26., 0.);
        let label = if self.unread > 99 {
            "99+".into()
        } else {
            self.unread.to_string()
        };
        ui.painter().rect_filled(
            egui::Rect::from_center_size(center, egui::vec2(34., 22.)),
            11,
            theme::ACCENT,
        );
        ui.painter().text(
            center,
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(14.),
            theme::BG,
        );
        nav.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                nav.enabled(),
                format!("Notifications, {} unread", self.unread),
            )
        });
    }
    pub fn toast(&mut self, ctx: &egui::Context) {
        let Some((message, until)) = &self.banner else {
            return;
        };
        let Some(wait) = until.checked_duration_since(Instant::now()) else {
            self.banner = None;
            return;
        };
        ctx.request_repaint_after(wait);
        egui::Area::new(egui::Id::unique("notification toast"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-20., 72.))
            .movable(false)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(theme::SURFACE)
                    .stroke(egui::Stroke::new(1., theme::ACCENT))
                    .corner_radius(12)
                    .inner_margin(14)
                    .show(ui, |ui| {
                        ui.set_width(300.);
                        ui.colored_label(
                            theme::ACCENT,
                            format!("Notifications · {} unread", self.unread),
                        );
                        ui.label(message.as_str());
                    });
            });
    }
}
#[test]
fn baseline_dedup_deltas_and_read() {
    let mut a = Alerts::default();
    let page = |id: &str, author: &str, likes| {
        Ok(api::Page {
            posts: vec![api::Post {
                id: id.into(),
                handle: author.into(),
                text: "@me hello".into(),
                likes,
                ..Default::default()
            }],
            profile: None,
            cursor: None,
        })
    };
    for id in ["1", "2", "2"] {
        a.finish("me", false, page(id, "friend", 0), false);
    }
    assert_eq!(a.unread, 1);
    for n in [8, 10, 10] {
        a.finish("me", true, page("9", "me", n), false);
    }
    assert_eq!(a.unread, 3);
    assert!(a.banner.is_some());
    a.read();
    assert_eq!(a.unread, 0);
    assert!(a.banner.is_none());
}
