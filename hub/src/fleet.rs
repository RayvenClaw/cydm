// Copyright (C) 2026 RayvenClaw
// SPDX-License-Identifier: GPL-3.0-only
//! Connections to the displays, keeping their plugins in step with the library, and firmware rollouts.

use crate::store::{Device, SMALL_PLUGIN, hex, now, sha256, valid_name};
use crate::{App, pack};
use axum::body::Bytes;
use axum::extract::ws::{Message, WebSocket};
use p256::ecdsa::{Signature, VerifyingKey, signature::Verifier};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{Notify, mpsc, oneshot};
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep, timeout};

const POLL: Duration = Duration::from_secs(10);
/// The same while no page is open. What has to be noticed then are errors, restarts and what a rotation has to turn.
const POLL_ALONE: Duration = Duration::from_secs(30);
/// The same while somebody looks at the display's page.
const POLL_WATCHED: Duration = Duration::from_secs(2);
const ANSWER: Duration = Duration::from_secs(30);
const MAX_ANSWER: usize = 1024 * 1024;
const MAX_PENDING: usize = 32;
/// The firmware confirms itself after 20 s; until then a crash brings the old version back.
const CONFIRMED_UPTIME: u64 = 25;
/// The display drops its old token after 90 s. Until then it may roll back to a version that needs it.
const TOKEN_UPTIME: u64 = 120;

pub struct Reply {
    pub status: u16,
    pub kind: String,
    pub body: Vec<u8>,
}

struct Call {
    header: Value,
    body: Vec<u8>,
    answer: oneshot::Sender<Reply>,
}

pub struct Live {
    calls: mpsc::Sender<Call>,
    pub since: Instant,
    pub log: Mutex<VecDeque<String>>,
    /// Why a library plugin could not be installed, with the version that failed so it is not retried forever.
    pub errors: Mutex<HashMap<String, (String, String)>>,
    pub wake: Notify,
    /// The last picture, as a PNG, and its number, which the display uses to answer "unchanged".
    screen: Mutex<Option<(u32, Bytes)>>,
    /// When that was. Held while asking, so several open pages cost the display one picture.
    looked: tokio::sync::Mutex<Option<Instant>>,
    /// What the rotation saw on screen last, and since when.
    pub turned: Mutex<(String, u64)>,
}

pub struct Pending {
    pub ip: String,
    /// What the display calls itself.
    pub name: String,
    pub code: String,
    /// The ID is known but the key is not: a reset display, or an impostor.
    pub replaces: bool,
    key: String,
    approved: Arc<Notify>,
}

impl Live {
    pub async fn call(&self, method: &str, path: &str, query: &str, body: impl Into<Vec<u8>>) -> Result<Reply, String> {
        let (tx, rx) = oneshot::channel();
        let header = json!({"method": method, "path": path, "query": query});
        let call = Call { header, body: body.into(), answer: tx };
        self.calls.send(call).await.map_err(|_| "The display is offline")?;
        rx.await.map_err(|_| "The display did not answer".into())
    }

    /// For calls that answer with a text: Err holds the display's own explanation.
    pub async fn order(&self, method: &str, path: &str, query: &str, body: impl Into<Vec<u8>>) -> Result<(), String> {
        let r = self.call(method, path, query, body).await?;
        if r.status == 200 { Ok(()) } else { Err(String::from_utf8_lossy(&r.body).into_owned()) }
    }

    /// The current picture. Sending it stops the display for a moment, so firmware 1.3 only does that if it changed.
    pub async fn screen(&self) -> Option<Bytes> {
        let known = self.screen.lock().unwrap().clone();
        let have = known.as_ref().map(|(n, _)| format!("have={n}")).unwrap_or_default();
        let r = self.call("GET", "/api/screen.bmp", &have, "").await.ok().filter(|r| r.status == 200 && r.kind == "image/bmp")?;
        if r.body.is_empty() {
            return known.map(|(_, b)| b);
        }
        let number = r.body.get(6..10).map_or(0, |n| u32::from_le_bytes(n.try_into().unwrap()));
        let picture = Bytes::from(pack::png(&r.body).unwrap_or(r.body));
        *self.screen.lock().unwrap() = (number != 0).then(|| (number, picture.clone()));
        Some(picture)
    }

    /// The picture for an open page, at most this old.
    pub async fn screen_within(&self, age: Duration) -> Option<Bytes> {
        let mut looked = self.looked.lock().await;
        if looked.is_some_and(|t| t.elapsed() < age)
            && let Some((_, b)) = &*self.screen.lock().unwrap()
        {
            return Some(b.clone());
        }
        let picture = self.screen().await;
        *looked = Some(Instant::now());
        picture
    }

    async fn json(&self, path: &str, query: &str) -> Result<Value, String> {
        let r = self.call("GET", path, query, "").await?;
        serde_json::from_slice(&r.body).map_err(|e| e.to_string())
    }
}

fn message(header: &Value, body: &[u8]) -> Message {
    let mut m = header.to_string().into_bytes();
    m.push(b'\n');
    m.extend_from_slice(body);
    Message::Binary(Bytes::from(m))
}

/// What a display presents when it connects.
pub struct Login {
    pub id: String,
    pub key: Option<String>,
    pub token: Option<String>,
    pub ip: String,
}

/// True if `proof` is this display's signature over the number it was just sent.
fn proves(id: &str, key: &str, nonce: &str, proof: &str) -> bool {
    let point = unhex(key).and_then(|k| VerifyingKey::from_sec1_bytes(&k).ok());
    let signature = unhex(proof).and_then(|s| Signature::from_slice(&s).ok());
    let text = format!("CYDM-HUB-1\n{id}\n{nonce}");
    point.zip(signature).is_some_and(|(k, s)| k.verify(text.as_bytes(), &s).is_ok())
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    s.as_bytes().chunks(2).map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()).collect()
}

/// Lets a display in that is known, or that the administrator approves.
async fn admit(app: &App, ws: &mut WebSocket, login: &Login) -> bool {
    let id = &login.id;
    let known_token = |d: &Device| !d.token_hash.is_empty() && login.token.as_ref().is_some_and(|t| d.token_hash == sha256(t.as_bytes()));
    let Some(key) = &login.key else {
        let ok = app.data.lock().unwrap().devices.get(id).is_some_and(known_token);
        if !ok {
            println!("{id} was refused: firmware older than 1.2 can only connect if the hub already knows it");
        }
        return ok;
    };
    let nonce = hex(&rand::random::<[u8; 16]>());
    if ws.send(message(&json!({"nonce": nonce}), b"")).await.is_err() {
        return false;
    }
    // A display that was connected before starts with a ping.
    let text = async {
        loop {
            match ws.recv().await?.ok()? {
                Message::Text(t) => return Some(t),
                Message::Close(_) => return None,
                _ => {}
            }
        }
    };
    let Ok(Some(t)) = timeout(ANSWER, text).await else { return false };
    let answer: Value = serde_json::from_str(&t).unwrap_or_default();
    if !proves(id, key, &nonce, answer["proof"].as_str().unwrap_or_default()) {
        println!("{id} was refused: wrong signature");
        return false;
    }
    let (known, moves) = {
        let data = app.data.lock().unwrap();
        let d = data.devices.get(id);
        (d.is_some_and(|d| d.key == *key), d.is_some_and(|d| d.key.is_empty() && known_token(d)))
    };
    if moves {
        println!("{id} now logs in with its key");
        return app.change(|d| d.devices.get_mut(id).map(|d| d.key = key.clone())).is_ok();
    }
    known || {
        let name = answer["name"].as_str().unwrap_or(id).to_owned();
        let code = sha256(format!("{key}{nonce}").as_bytes())[..6].to_uppercase();
        wait_for_approval(app, ws, login, key, name, code).await
    }
}

/// Runs for as long as the display stays connected.
pub async fn serve(app: Arc<App>, mut ws: WebSocket, login: Login) {
    if !admit(&app, &mut ws, &login).await {
        return;
    }
    let id = login.id;
    if ws.send(message(&json!({"hello": "ready"}), b"")).await.is_err() {
        return;
    }
    let (tx, mut calls) = mpsc::channel::<Call>(16);
    let live = Arc::new(Live {
        calls: tx,
        since: Instant::now(),
        log: Mutex::default(),
        errors: Mutex::default(),
        wake: Notify::new(),
        screen: Mutex::default(),
        looked: Default::default(),
        turned: Mutex::default(),
    });
    app.live.lock().unwrap().insert(id.clone(), live.clone());
    app.touch();
    println!("{id} connected");
    let keeper = tokio::spawn(maintain(app.clone(), id.clone(), live.clone()));

    let mut number = 0u64;
    loop {
        tokio::select! {
            call = calls.recv() => {
                let Some(mut call) = call else { break };
                number += 1;
                call.header["id"] = number.into();
                if ws.send(message(&call.header, &call.body)).await.is_err() { break }
                match timeout(ANSWER, answer(&mut ws, number)).await {
                    Ok(Some(reply)) => { let _ = call.answer.send(reply); }
                    _ => break,
                }
            }
            m = ws.recv() => match m {
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(_)) => {}
            }
        }
    }
    keeper.abort();
    let mut all = app.live.lock().unwrap();
    // A reconnect may already have taken this place.
    if all.get(&id).is_some_and(|l| Arc::ptr_eq(l, &live)) {
        all.remove(&id);
        drop(all);
        app.touch();
        println!("{id} disconnected");
    }
}

async fn answer(ws: &mut WebSocket, number: u64) -> Option<Reply> {
    let mut reply: Option<Reply> = None;
    loop {
        match ws.recv().await?.ok()? {
            Message::Text(t) => {
                let v: Value = serde_json::from_str(&t).ok()?;
                if v["id"] != number {
                    continue;
                }
                if v["end"] == true {
                    return reply;
                }
                let kind = v["type"].as_str().unwrap_or_default().to_owned();
                reply = Some(Reply { status: v["status"].as_u64()? as u16, kind, body: Vec::new() });
            }
            Message::Binary(b) => {
                let r = reply.as_mut()?;
                if r.body.len() + b.len() > MAX_ANSWER {
                    return None;
                }
                r.body.extend_from_slice(&b);
            }
            Message::Close(_) => return None,
            _ => {}
        }
    }
}

async fn wait_for_approval(app: &App, ws: &mut WebSocket, login: &Login, key: &str, name: String, code: String) -> bool {
    let id = login.id.as_str();
    let approved = Arc::new(Notify::new());
    {
        let replaces = app.data.lock().unwrap().devices.contains_key(id);
        let mut pending = app.pending.lock().unwrap();
        if pending.len() >= MAX_PENDING && !pending.contains_key(id) {
            return false;
        }
        let ip = login.ip.clone();
        pending.insert(id.to_owned(), Pending { ip, name, code, replaces, key: key.to_owned(), approved: approved.clone() });
    }
    app.touch();
    println!("{id} is waiting for approval");
    let ok = ws.send(message(&json!({"hello": "pending"}), b"")).await.is_ok()
        && loop {
            tokio::select! {
                _ = approved.notified() => break true,
                m = ws.recv() => if !matches!(m, Some(Ok(ref m)) if !matches!(m, Message::Close(_))) { break false }
            }
        };
    let mut pending = app.pending.lock().unwrap();
    if pending.get(id).is_some_and(|p| Arc::ptr_eq(&p.approved, &approved)) {
        pending.remove(id);
    }
    drop(pending);
    app.touch();
    ok
}

/// `code` is what the administrator saw. If another key took this place since, nothing is approved.
pub fn approve(app: &App, id: &str, code: &str, name: &str) -> Result<(), String> {
    let name = if name.is_empty() { None } else { Some(valid_name(name)?.to_owned()) };
    let p = {
        let mut pending = app.pending.lock().unwrap();
        if pending.get(id).is_none_or(|p| p.code != code) {
            return Err("This display is no longer waiting, or its code changed".into());
        }
        pending.remove(id).unwrap()
    };
    app.change(|d| {
        let d = d.devices.entry(id.to_owned()).or_insert_with(Device::default);
        d.key = p.key;
        d.token_hash.clear();
        d.rename = name.filter(|n| *n != p.name);
    })?;
    p.approved.notify_one();
    Ok(())
}

async fn maintain(app: Arc<App>, id: String, live: Arc<Live>) {
    let mut next_line = 0;
    let mut first = true;
    loop {
        let round = async {
            refresh(&app, &id, &live).await?;
            if std::mem::take(&mut first) {
                app.change(|_| ())?; // keeps the details of a display that is offline after a hub restart
            }
            // Firmware 1.3 says how far its log goes, which saves asking for nothing.
            let end = app.data.lock().unwrap().devices.get(&id).and_then(|d| d.state["log"].as_u64());
            if end != Some(next_line) {
                let log = live.json("/api/log", &format!("since={next_line}")).await?;
                next_line = log["next"].as_u64().unwrap_or(0);
                let mut lines = live.log.lock().unwrap();
                lines.extend(log["lines"].as_array().into_iter().flatten().filter_map(|l| l.as_str().map(str::to_owned)));
                let extra = lines.len().saturating_sub(200);
                lines.drain(..extra);
                drop(lines);
                if app.watched(&id) {
                    app.touch(); // only its own page shows the log
                }
            }
            if sync(&app, &id, &live).await? {
                refresh(&app, &id, &live).await?;
            }
            Ok::<(), String>(())
        };
        if let Err(e) = round.await {
            eprintln!("{id}: {e}");
        }
        let pause = match app.looking.load(Relaxed) {
            _ if app.watched(&id) => POLL_WATCHED,
            0 => POLL_ALONE,
            _ => POLL,
        };
        tokio::select! { _ = sleep(pause) => {}, _ = live.wake.notified() => {} }
    }
}

pub async fn refresh(app: &App, id: &str, live: &Live) -> Result<(), String> {
    let rev = app.data.lock().unwrap().devices.get(id).and_then(|d| d.state["plugins_rev"].as_str().map(str::to_owned));
    let mut state = live.json("/api/state", &rev.map(|r| format!("plugins={r}")).unwrap_or_default()).await?;
    let mut token_done = false;
    let mut changed = app.watched(id);
    let mut events = Vec::new();
    if let Some(d) = app.data.lock().unwrap().devices.get_mut(id) {
        events = news(d, &state);
        // What did not fit may fit now that there is a card.
        if d.state["storage"] != state["storage"] {
            live.errors.lock().unwrap().clear();
        }
        // Left out by the display when nothing about its plugins changed.
        if state["plugins"].is_null() {
            state["plugins"] = d.state["plugins"].take();
        }
        changed |= differs(&d.state, &state);
        d.state = state;
        d.last_seen = now();
        token_done = !d.key.is_empty() && !d.token_hash.is_empty() && d.state["uptime"].as_u64() > Some(TOKEN_UPTIME);
    }
    if changed {
        app.touch();
    }
    if token_done {
        app.change(|d| d.devices.get_mut(id).map(|d| d.token_hash.clear()))?;
    }
    if !events.is_empty() {
        app.change(|d| events.into_iter().for_each(|(bad, text)| d.event(id, bad, text)))?;
    }
    Ok(())
}

/// Measurements change all the time. Unless somebody looks at this display, it is enough that pages renew them now and then.
fn differs(old: &Value, new: &Value) -> bool {
    const MEASURED: [&str; 5] = ["uptime", "rssi", "heap", "min_heap", "log"];
    let (Some(a), Some(b)) = (old.as_object(), new.as_object()) else { return true };
    a.len() != b.len() || b.iter().any(|(k, v)| !MEASURED.contains(&k.as_str()) && a.get(k) != Some(v))
}

/// What is worth remembering about the difference between the last known state and this one.
fn news(d: &Device, new: &Value) -> Vec<(bool, String)> {
    let old = &d.state;
    let text = |v: &Value| v.as_str().unwrap_or("").to_owned();
    let mut out = Vec::new();
    let boot = |seen: u64, s: &Value| Some(seen.saturating_sub(s["uptime"].as_u64()?));
    if old["version"].is_string() && old["version"] != new["version"] {
        out.push((false, format!("Changed from version {} to {}", text(&old["version"]), text(&new["version"]))));
    } else if boot(d.last_seen, old).zip(boot(now(), new)).is_some_and(|(a, b)| b > a + 30) {
        // ponytail: the display's uptime starts over after 49 days, which looks like a restart.
        let why = text(&new["restart"]);
        out.push((BAD_RESTARTS.contains(&why.as_str()), format!("Restarted: {}", if why.is_empty() { "unknown reason" } else { &why })));
    }
    for p in new["plugins"].as_array().into_iter().flatten() {
        let e = text(&p["error"]);
        if !e.is_empty() && d.plugin(p["id"].as_str().unwrap_or("")).is_none_or(|o| o["error"] != p["error"]) {
            out.push((true, format!("{} stopped: {e}", text(&p["name"]))));
        }
    }
    out
}

/// Reasons given by restartReason() in src/main.cpp that nobody asked for.
pub const BAD_RESTARTS: [&str; 2] = ["crash", "stopped responding"];

#[derive(Debug, PartialEq)]
enum Step {
    Rename(String),
    Delete(String),
    Install { plugin: String, hash: String, source: String, fresh: bool },
    Configure { plugin: String, rev: u64, body: String },
}

fn next_step(app: &App, id: &str, live: &Live) -> Option<Step> {
    let data = app.data.lock().unwrap();
    let d = data.devices.get(id)?;
    if let Some(n) = &d.rename {
        return Some(Step::Rename(n.clone()));
    }
    if let Some(p) = d.remove.iter().next() {
        return Some(Step::Delete(p.clone()));
    }
    let errors = live.errors.lock().unwrap();
    for (plugin, &applied) in &d.installed {
        let Some(lib) = data.plugins.get(plugin) else { continue };
        if errors.get(plugin).is_some_and(|(hash, _)| *hash == lib.hash) {
            continue;
        }
        let there = d.plugin(plugin);
        if there.is_none_or(|p| p["hash"] != lib.hash.as_str()) {
            return Some(Step::Install {
                plugin: plugin.clone(),
                hash: lib.hash.clone(),
                source: lib.source.clone(),
                fresh: there.is_none(),
            });
        }
        if !lib.settings.is_empty() && applied != lib.settings_rev {
            return Some(Step::Configure { plugin: plugin.clone(), rev: lib.settings_rev, body: json!(lib.settings).to_string() });
        }
    }
    None
}

/// Displays often have no larger piece of free memory than a few times this.
const PART: usize = 8 * 1024;

async fn send_plugin(app: &App, id: &str, live: &Live, plugin: &str, source: String) -> Result<Reply, String> {
    let limit = app.data.lock().unwrap().devices.get(id).and_then(|d| d.state["storage"]["limit"].as_u64()).unwrap_or(0);
    if limit == 0 && source.len() <= SMALL_PLUGIN {
        return live.call("POST", "/api/plugin", &format!("id={plugin}"), source).await; // before 1.4
    }
    if source.len() as u64 > limit {
        let body = "It is larger than 32 KB, which needs firmware 1.4 and an SD card in the display".into();
        return Ok(Reply { status: 413, kind: String::new(), body });
    }
    for (n, part) in source.as_bytes().chunks(PART).enumerate() {
        let r = live.call("POST", "/api/plugin", &format!("id={plugin}&at={}", n * PART), part).await?;
        if r.status != 200 {
            return Ok(r);
        }
    }
    live.call("POST", "/api/plugin", &format!("id={plugin}&size={}", source.len()), "").await
}

/// Brings the display in line with the library. True if anything changed on it.
async fn sync(app: &App, id: &str, live: &Live) -> Result<bool, String> {
    let mut changed = false;
    while let Some(step) = next_step(app, id, live) {
        changed = true;
        match step {
            Step::Rename(name) => {
                let _ = live.call("POST", "/api/device", "", json!({"name": name}).to_string()).await?;
                app.change(|d| {
                    if let Some(d) = d.devices.get_mut(id) {
                        d.state["device"]["name"] = name.clone().into();
                        d.rename.take_if(|n| *n == name); // unless it was renamed again meanwhile
                    }
                })?;
            }
            Step::Delete(p) => {
                // The only refusal is "No such plugin", which is what was wanted.
                let _ = live.call("DELETE", "/api/plugin", &format!("id={p}"), "").await?;
                app.change(|d| d.devices.get_mut(id).map(|d| d.remove.remove(&p)))?;
            }
            Step::Install { plugin, hash, source, fresh } => {
                let r = send_plugin(app, id, live, &plugin, source).await?;
                if r.status != 200 {
                    live.errors.lock().unwrap().insert(plugin, (hash, String::from_utf8_lossy(&r.body).into_owned()));
                    app.touch();
                    continue;
                }
                live.errors.lock().unwrap().remove(&plugin);
                if fresh {
                    app.change(|d| d.devices.get_mut(id).and_then(|d| d.installed.get_mut(&plugin)).map(|rev| *rev = 0))?;
                }
                refresh(app, id, live).await?;
            }
            Step::Configure { plugin, rev, body } => {
                let r = live.call("POST", "/api/settings", &format!("id={plugin}"), body).await?;
                if r.status != 200 {
                    let hash = app.data.lock().unwrap().plugins.get(&plugin).map(|p| p.hash.clone()).unwrap_or_default();
                    live.errors.lock().unwrap().insert(plugin.clone(), (hash, String::from_utf8_lossy(&r.body).into_owned()));
                    app.touch();
                    continue;
                }
                app.change(|d| d.devices.get_mut(id).and_then(|d| d.installed.get_mut(&plugin)).map(|v| *v = rev))?;
            }
        }
    }
    Ok(changed)
}

// ---- firmware

#[derive(Clone, PartialEq)]
pub enum Progress {
    Waiting,
    Updating,
    Done,
    Failed(String),
    Skipped,
}

pub struct Rollout {
    pub version: String,
    pub running: bool,
    pub items: Vec<(String, Progress)>,
}

const PARALLEL: usize = 4;

/// The first display goes alone, so a bad version cannot take out the whole fleet. Once it is back and confirmed,
/// the others follow several at a time. After a failure no further display is started.
async fn first_then_rest<F>(count: usize, work: impl Fn(usize) -> F, set: impl Fn(usize, Progress))
where
    F: Future<Output = Result<(), String>> + Send + 'static,
{
    let mut waiting = 0..count;
    let mut running = JoinSet::new();
    let mut allowed = 1;
    loop {
        while running.len() < allowed
            && let Some(n) = waiting.next()
        {
            set(n, Progress::Updating);
            let job = work(n);
            running.spawn(async move { (n, job.await) });
        }
        match running.join_next().await {
            Some(Ok((n, Ok(())))) => {
                set(n, Progress::Done);
                allowed = if allowed == 0 { 0 } else { PARALLEL };
            }
            Some(Ok((n, Err(e)))) => {
                set(n, Progress::Failed(e));
                allowed = 0;
            }
            Some(Err(_)) => allowed = 0,
            None => break,
        }
    }
    waiting.for_each(|n| set(n, Progress::Skipped));
}

pub fn start_rollout(app: &Arc<App>, sha: &str, ids: Vec<String>) -> Result<(), String> {
    let version = app.data.lock().unwrap().firmware.get(sha).ok_or("No such firmware")?.version.clone();
    if ids.is_empty() {
        return Err("Choose at least one display".into());
    }
    let mut current = app.rollout.lock().unwrap();
    if current.as_ref().is_some_and(|r| r.running) {
        return Err("Another update is still running".into());
    }
    *current =
        Some(Rollout { version: version.clone(), running: true, items: ids.iter().map(|i| (i.clone(), Progress::Waiting)).collect() });
    drop(current);
    app.touch();
    let (app, sha) = (app.clone(), sha.to_owned());
    tokio::spawn(async move {
        let set = |n: usize, p: Progress| {
            if let Progress::Failed(e) = &p {
                eprintln!("{}: update to {version} failed: {e}", ids[n]);
                let _ = app.change(|d| d.event(&ids[n], true, format!("Update to {version} failed: {e}")));
            }
            if let Some(r) = app.rollout.lock().unwrap().as_mut() {
                r.items[n].1 = p;
            }
            app.touch();
        };
        let work = |n: usize| {
            let (app, id, sha, version) = (app.clone(), ids[n].clone(), sha.clone(), version.clone());
            async move { update(&app, &id, &sha, &version).await }
        };
        first_then_rest(ids.len(), work, set).await;
        if let Some(r) = app.rollout.lock().unwrap().as_mut() {
            r.running = false;
        }
        app.touch();
    });
    Ok(())
}

async fn update(app: &App, id: &str, sha: &str, version: &str) -> Result<(), String> {
    let state = |key: &str| app.data.lock().unwrap().devices.get(id).map(|d| d.state[key].clone()).unwrap_or_default();
    let live = app.live(id).ok_or("The display is offline")?;
    refresh(app, id, &live).await?;
    if state("version") == version {
        return Ok(());
    }
    live.order("POST", "/api/pull", "", json!({"path": format!("/device/firmware/{sha}")}).to_string()).await?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(400) {
        sleep(Duration::from_secs(2)).await;
        let Some(new) = app.live(id).filter(|l| !Arc::ptr_eq(l, &live)) else { continue };
        if refresh(app, id, &new).await.is_err() {
            continue;
        }
        if state("version") != version {
            // Firmware 1.1.0 reconnects for a moment between installing and restarting.
            if new.since.elapsed() < app.settle {
                continue;
            }
            return Err(format!("It came back with version {}. See its log.", state("version").as_str().unwrap_or("?")));
        }
        if state("uptime").as_u64().unwrap_or(0) >= CONFIRMED_UPTIME {
            return Ok(());
        }
    }
    Err("It did not come back within 7 minutes".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How a rollout to nine displays ends, and how many were updating at the same time at most.
    async fn roll(bad: Option<usize>) -> (Vec<char>, usize) {
        let shown = Arc::new(Mutex::new(vec!['w'; 9]));
        let most = Arc::new(Mutex::new(0));
        let (s, m) = (shown.clone(), most.clone());
        let work = move |n: usize| {
            let (s, m) = (s.clone(), m.clone());
            async move {
                sleep(Duration::from_millis(20)).await;
                let at_once = s.lock().unwrap().iter().filter(|&&c| c == 'u').count();
                assert!(n > 0 || at_once == 1, "the first one goes alone");
                let mut m = m.lock().unwrap();
                *m = at_once.max(*m);
                if bad == Some(n) { Err("no".into()) } else { Ok(()) }
            }
        };
        let set = |n: usize, p: Progress| {
            shown.lock().unwrap()[n] = match p {
                Progress::Waiting => 'w',
                Progress::Updating => 'u',
                Progress::Done => 'd',
                Progress::Failed(_) => 'f',
                Progress::Skipped => 's',
            }
        };
        first_then_rest(9, work, set).await;
        let (shown, most) = (shown.lock().unwrap().clone(), *most.lock().unwrap());
        (shown, most)
    }

    #[tokio::test]
    async fn a_rollout_starts_with_one_and_stops_at_a_failure() {
        assert_eq!(roll(None).await, (vec!['d'; 9], PARALLEL));
        let (first, most) = roll(Some(0)).await;
        assert_eq!((first.iter().collect::<String>().as_str(), most), ("fssssssss", 1));
        let later: String = roll(Some(2)).await.0.iter().collect();
        assert!(later.starts_with("ddf") && later.ends_with('s') && !later.contains(['u', 'w']), "{later}");
    }
}
