// Copyright (C) 2026 RayvenClaw
// SPDX-License-Identifier: GPL-3.0-only
//! Keeps open pages up to date. The browser says over a WebSocket which page it shows and gets that page again
//! whenever it changes, after the first time only the parts that did, and the pictures of the displays on it, each after the 12 characters of the display's ID.
//! app.js puts both in place.

use crate::{App, pack, pages, web};
use axum::body::Bytes;
use axum::extract::Query;
use axum::extract::ws::{CloseFrame, Message, WebSocket};
use axum::http::Uri;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;
use tokio::sync::{Notify, mpsc};
use tokio::time::{Instant, interval, sleep, sleep_until};

/// Changes often come several at a time.
const SETTLE: Duration = Duration::from_millis(100);
/// Texts like "5 min ago" change by themselves. The ping also keeps proxies from closing the connection.
const IDLE: Duration = Duration::from_secs(30);
const PICTURE: Duration = Duration::from_secs(2);
/// Sending a picture stops a display for a moment, so many of them have to do with fewer.
const OVERVIEW: Duration = Duration::from_secs(15);
/// app.js then loads the page again, which leads to the login.
const LOGGED_OUT: u16 = 4401;

/// The page at an address, without the result of an action, which only the browser that asked for it shows.
fn render(app: &App, view: &str) -> Option<String> {
    let uri: Uri = view.parse().ok()?;
    let Query(mut q) = Query::<HashMap<String, String>>::try_from_uri(&uri).ok()?;
    q.remove("ok");
    q.remove("err");
    let parts: Vec<&str> = uri.path().trim_matches('/').split('/').collect();
    let page = match parts[..] {
        [""] => pages::fleet(app, &q),
        ["d", id] => pages::device(app, id, &q),
        ["d", id, "plugin", plugin] => pages::plugin_settings(app, id, plugin, &q),
        ["plugins"] => pages::library(app, &q),
        ["plugins", id] => pages::plugin(app, id, &q),
        ["schedules"] => pages::schedules(app, &q),
        ["activity"] => pages::activity(app, &q),
        ["firmware"] => pages::firmware(app, &q),
        _ => return None,
    };
    Some(page.0)
}

/// Fetches the picture of a display for as long as this exists.
struct Watch {
    app: Arc<App>,
    id: String,
    /// The one display somebody works with, not one of many in the overview.
    close: bool,
    again: Arc<Notify>,
    task: tokio::task::JoinHandle<()>,
}

impl Watch {
    fn new(app: &Arc<App>, id: &str, close: bool, to: mpsc::Sender<Bytes>) -> Watch {
        if close {
            *app.watched.lock().unwrap().entry(id.to_owned()).or_default() += 1;
            if let Some(l) = app.live(id) {
                l.wake.notify_one();
            }
        }
        let again = Arc::new(Notify::new());
        let (hub, dev, now) = (app.clone(), id.to_owned(), again.clone());
        let pause = if close { PICTURE } else { OVERVIEW };
        let task = tokio::spawn(async move {
            let mut last = Bytes::new();
            let mut age = pause / 2;
            loop {
                if let Some(l) = hub.live(&dev)
                    && let Some(picture) = l.screen_within(age).await
                    && picture != last
                {
                    let message = [dev.as_bytes(), &picture].concat();
                    last = picture;
                    if to.send(message.into()).await.is_err() {
                        return;
                    }
                }
                age = tokio::select! { _ = sleep(pause) => pause / 2, _ = now.notified() => Duration::ZERO };
            }
        });
        Watch { app: app.clone(), id: id.to_owned(), close, again, task }
    }

    fn tap(&self, x: u16, y: u16) {
        let Some(l) = self.app.live(&self.id) else { return };
        let again = self.again.clone();
        tokio::spawn(async move {
            let _ = l.order("POST", "/api/tap", &format!("x={x}&y={y}"), "").await;
            sleep(Duration::from_millis(300)).await;
            again.notify_one();
            l.wake.notify_one();
        });
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.task.abort();
        if !self.close {
            return;
        }
        let mut all = self.app.watched.lock().unwrap();
        if let Some(n) = all.get_mut(&self.id) {
            *n -= 1;
            if *n == 0 {
                all.remove(&self.id);
            }
        }
    }
}

/// Counts a page that somebody has in view. One in a background tab is not.
struct Look(Arc<App>);

impl Look {
    fn new(app: &Arc<App>) -> Look {
        if app.looking.fetch_add(1, Relaxed) == 0 {
            app.wake_all(); // nobody has asked the displays for a while
        }
        Look(app.clone())
    }
}

impl Drop for Look {
    fn drop(&mut self) {
        self.0.looking.fetch_sub(1, Relaxed);
    }
}

/// `session` is None for a script that sent the password itself.
pub async fn serve(app: Arc<App>, mut ws: WebSocket, session: Option<String>) {
    let mut changed = app.changed.subscribe();
    let (tx, mut pictures) = mpsc::channel(1);
    let mut watches: Vec<Watch> = Vec::new();
    let (mut view, mut sent) = (String::new(), String::new());
    // Whether the page can put changed parts in place, and unpack.
    let mut parts = false;
    let mut look = None;
    let mut due: Option<Instant> = None;
    let mut idle = interval(IDLE);
    loop {
        tokio::select! {
            m = ws.recv() => match m {
                Some(Ok(Message::Text(t))) => {
                    let v: Value = serde_json::from_str(&t).unwrap_or_default();
                    if let Some(to) = v["view"].as_str() {
                        parts = v["parts"] == true;
                        // A page in the background asks for none. When it is back, it needs only what changed meanwhile.
                        if !to.is_empty() && view != to {
                            view = to.to_owned();
                            sent.clear();
                        }
                        look = if to.is_empty() { None } else { look.or_else(|| Some(Look::new(&app))) };
                        due = Some(Instant::now());
                    } else if let Some(wanted) = v["screens"].as_object() {
                        // By ID, with true for the one to follow closely.
                        watches.retain(|w| wanted.get(&w.id).is_some_and(|close| *close == w.close));
                        for (id, close) in wanted {
                            if !watches.iter().any(|w| w.id == *id) && app.data.lock().unwrap().devices.contains_key(id) {
                                watches.push(Watch::new(&app, id, *close == true, tx.clone()));
                            }
                        }
                    } else if let (Some(id), Some(x), Some(y)) = (v["tap"].as_str(), v["x"].as_u64(), v["y"].as_u64())
                        && let Some(w) = watches.iter().find(|w| w.id == id)
                    {
                        w.tap(x.min(4095) as u16, y.min(4095) as u16);
                    }
                }
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return,
                Some(Ok(_)) => {}
            },
            Some(picture) = pictures.recv() => {
                if ws.send(Message::Binary(picture)).await.is_err() { return }
            }
            _ = changed.changed() => due = due.or(Some(Instant::now() + SETTLE)),
            _ = idle.tick() => {
                due = due.or(Some(Instant::now()));
                if ws.send(Message::Ping(Bytes::new())).await.is_err() { return }
            }
            _ = sleep_until(due.unwrap_or_else(Instant::now)), if due.is_some() => {
                due = None;
                if session.as_ref().is_some_and(|key| !web::valid_session(&app, key)) {
                    let _ = ws.send(Message::Close(Some(CloseFrame { code: LOGGED_OUT, reason: "Logged out".into() }))).await;
                    return;
                }
                if look.is_some()
                    && let Some(page) = render(&app, &view).filter(|p| *p != sent) {
                    let message = match sent.as_str() {
                        _ if !parts => Message::Text(page.as_str().into()),
                        "" => Message::Binary(pack::gzip(page.as_bytes()).into()),
                        old => Message::Text(pack::changes(old, &page).to_string().into()),
                    };
                    if ws.send(message).await.is_err() { return }
                    sent = page;
                }
            }
        }
    }
}
