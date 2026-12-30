// Copyright (C) 2026 RayvenClaw
// SPDX-License-Identifier: GPL-3.0-only
//! Routes, login and form handling.

use crate::fleet::{self, Live};
use crate::store::{self, Action, Firmware, Releases, Rotation, Schedule, now, sha256, valid_plugin_id};
use crate::{App, clock, github, live, pack, pages};
use axum::extract::{ConnectInfo, DefaultBodyLimit, Form, Multipart, Path, Query, Request, State, WebSocketUpgrade};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Router, serve as run};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use subtle::ConstantTimeEq;

type Hub = State<Arc<App>>;
type Fields = Form<Vec<(String, String)>>;
const SESSION: u64 = 30 * 24 * 3600;
/// The page asks for a new address when the style changes.
const KEEP: &str = "max-age=604800";

pub async fn serve(listener: tokio::net::TcpListener, app: Arc<App>) -> std::io::Result<()> {
    let admin = Router::new()
        .route("/", get(fleet_page))
        .route("/live", get(live_socket))
        .route("/approve/{id}", post(approve))
        .route("/together", post(together))
        .route("/d/{id}", get(device_page))
        .route("/d/{id}/live", get(live_page).post(tap))
        .route("/d/{id}/log", get(log_page))
        .route("/d/{id}/screen", get(screen))
        .route("/d/{id}/run", post(run_plugin))
        .route("/d/{id}/device", post(device_settings))
        .route("/d/{id}/name", post(rename))
        .route("/d/{id}/restart", post(restart))
        .route("/d/{id}/rotation", post(rotation))
        .route("/d/{id}/forget", post(forget))
        .route("/d/{id}/firmware", post(upload_to_device))
        .route("/d/{id}/update", post(update_device))
        .route("/d/{id}/latest", post(latest_to_device))
        .route("/d/{id}/releases", post(releases_for_device))
        .route("/d/{id}/brightness", post(brightness))
        .route("/d/{id}/plugins", post(upload_plugins_to_device))
        .route("/d/{id}/install", post(install_plugin))
        .route("/d/{id}/uninstall", post(uninstall_plugin))
        .route("/d/{id}/plugin/{plugin}", get(plugin_settings_page).post(plugin_settings))
        .route("/d/{id}/plugin/{plugin}/library", post(to_library))
        .route("/d/{id}/plugin/{plugin}/delete", post(delete_from_device))
        .route("/plugins", get(library_page).post(upload_plugins))
        .route("/plugins/save", post(save_plugin))
        .route("/plugins/{id}", get(plugin_page))
        .route("/plugins/{id}/devices", post(plugin_devices))
        .route("/plugins/{id}/settings", post(shared_settings))
        .route("/plugins/{id}/unshare", post(unshare))
        .route("/plugins/{id}/show", post(show_everywhere))
        .route("/plugins/{id}/delete", post(delete_plugin))
        .route("/schedules", get(schedules_page).post(add_schedule))
        .route("/schedules/{id}/run", post(run_schedule))
        .route("/schedules/{id}/delete", post(delete_schedule))
        .route("/activity", get(activity_page))
        .route("/firmware", get(firmware_page).post(upload_firmware))
        .route("/firmware/latest", post(latest_firmware))
        .route("/firmware/releases", post(check_releases))
        .route("/firmware/release", post(get_release))
        .route("/firmware/{sha}/install", post(install_firmware))
        .route("/firmware/{sha}/delete", post(delete_firmware))
        .route("/logout", post(logout))
        .layer(DefaultBodyLimit::max(store::MAX_FIRMWARE + 64 * 1024))
        .layer(middleware::from_fn_with_state(app.clone(), guard));
    let router = Router::new()
        .route("/login", get(|| async { pages::login(None) }).post(login))
        .route("/style.css", get(|| async { ([(header::CONTENT_TYPE, "text/css"), (header::CACHE_CONTROL, KEEP)], pages::STYLE) }))
        .route("/app.js", get(|| async { ([(header::CONTENT_TYPE, "text/javascript"), (header::CACHE_CONTROL, KEEP)], pages::SCRIPT) }))
        .route(
            "/favicon.svg",
            get(|| async { ([(header::CONTENT_TYPE, "image/svg+xml"), (header::CACHE_CONTROL, KEEP)], include_str!("favicon.svg")) }),
        )
        .route("/health", get(|| async { "ok" }))
        .route("/device/ws", get(device_socket))
        .route("/device/firmware/{sha}", get(device_firmware))
        .merge(admin)
        .layer(middleware::from_fn(compress))
        .layer(middleware::from_fn(harden))
        .with_state(app);
    run(listener, router.into_make_service_with_connect_info::<SocketAddr>()).await
}

/// Pages, style and script, for browsers that can unpack them.
async fn compress(req: Request, next: Next) -> Response {
    let text = |h: &HeaderMap, k| h.get(k).and_then(|v: &header::HeaderValue| v.to_str().ok()).unwrap_or("").to_owned();
    let able = text(req.headers(), header::ACCEPT_ENCODING).split(',').any(|e| e.trim() == "gzip");
    let r = next.run(req).await;
    let kind = text(r.headers(), header::CONTENT_TYPE);
    if !able || !(kind.starts_with("text/") || kind == "image/svg+xml") {
        return r;
    }
    let (mut head, body) = r.into_parts();
    let Ok(all) = axum::body::to_bytes(body, usize::MAX).await else { return StatusCode::INTERNAL_SERVER_ERROR.into_response() };
    head.headers.remove(header::CONTENT_LENGTH);
    head.headers.insert(header::CONTENT_ENCODING, "gzip".parse().unwrap());
    head.headers.insert(header::VARY, "Accept-Encoding".parse().unwrap());
    (head, pack::gzip(&all)).into_response()
}

// ---- access

/// The only script is app.js, so the browser may refuse every other one.
async fn harden(req: Request, next: Next) -> Response {
    let same_site = same_origin(req.headers());
    if req.method() != Method::GET && !same_site {
        return (StatusCode::FORBIDDEN, "This form was sent from another site").into_response();
    }
    let mut r = next.run(req).await;
    let h = r.headers_mut();
    let csp = "default-src 'none'; script-src 'self'; connect-src 'self'; style-src 'self'; img-src 'self' blob:; frame-src 'self'; form-action 'self'; frame-ancestors 'self'; base-uri 'none'";
    h.insert(header::CONTENT_SECURITY_POLICY, csp.parse().unwrap());
    h.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    h.insert(header::REFERRER_POLICY, "same-origin".parse().unwrap());
    h.entry(header::CACHE_CONTROL).or_insert("no-store".parse().unwrap());
    r
}

/// Browsers always send Origin with a POST; tools like curl do not.
fn same_origin(h: &HeaderMap) -> bool {
    let text = |k| h.get(k).and_then(|v: &header::HeaderValue| v.to_str().ok());
    match text(header::ORIGIN) {
        None => !h.contains_key(header::ORIGIN),
        Some(o) => o.split_once("://").is_some_and(|(_, host)| Some(host) == text(header::HOST)),
    }
}

fn session(h: &HeaderMap) -> Option<&str> {
    h.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split("; ")).find_map(|c| c.strip_prefix("cydm_hub="))
}

/// What is stored of a login: the cookie cannot be derived from it, and a new password ends it.
fn session_key(app: &App, cookie: &str) -> String {
    sha256(format!("{}\n{cookie}", app.password).as_bytes())
}

pub fn valid_session(app: &App, key: &str) -> bool {
    app.data.lock().unwrap().sessions.get(key).is_some_and(|&until| until > now())
}

async fn password_ok(app: &App, given: &str) -> bool {
    let _one_at_a_time = app.login.lock().await;
    // Comparing hashes hides the length too.
    let ok = bool::from(sha256(given.as_bytes()).as_bytes().ct_eq(sha256(app.password.as_bytes()).as_bytes()));
    if !ok {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    ok
}

async fn guard(State(app): Hub, req: Request, next: Next) -> Response {
    let known = session(req.headers()).is_some_and(|s| valid_session(&app, &session_key(&app, s)));
    let bearer =
        req.headers().get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).map(str::to_owned);
    let ok = known
        || match &bearer {
            Some(p) => password_ok(&app, p).await,
            None => false,
        };
    if ok {
        next.run(req).await
    } else if bearer.is_some() {
        (StatusCode::UNAUTHORIZED, "Wrong password").into_response()
    } else {
        Redirect::to("/login").into_response()
    }
}

async fn login(State(app): Hub, Form(f): Form<HashMap<String, String>>) -> Response {
    if !password_ok(&app, f.get("password").map_or("", |p| p)).await {
        return (StatusCode::UNAUTHORIZED, pages::login(Some("That password is not correct."))).into_response();
    }
    let id = store::hex(&rand::random::<[u8; 32]>());
    let saved = app.change(|d| {
        d.sessions.retain(|_, until| *until > now());
        d.sessions.insert(session_key(&app, &id), now() + SESSION);
    });
    if let Err(e) = saved {
        return (StatusCode::INTERNAL_SERVER_ERROR, pages::login(Some(&e))).into_response();
    }
    let cookie = format!("cydm_hub={id}; Path=/; HttpOnly; SameSite=Strict; Max-Age={SESSION}");
    ([(header::SET_COOKIE, cookie)], Redirect::to("/")).into_response()
}

async fn logout(State(app): Hub, h: HeaderMap) -> Response {
    if let Some(s) = session(&h) {
        let _ = app.change(|d| d.sessions.remove(&session_key(&app, s)));
    }
    ([(header::SET_COOKIE, "cydm_hub=; Path=/; Max-Age=0")], Redirect::to("/login")).into_response()
}

/// An open page. Opening a WebSocket is a GET, which harden() lets through, and the browser sends the cookie along
/// from pages of other servers on the same host.
async fn live_socket(State(app): Hub, h: HeaderMap, ws: WebSocketUpgrade) -> Response {
    if !same_origin(&h) {
        return (StatusCode::FORBIDDEN, "This page is from another site").into_response();
    }
    let key = session(&h).map(|s| session_key(&app, s)).filter(|k| valid_session(&app, k));
    ws.max_message_size(64 * 1024).on_upgrade(move |s| live::serve(app, s, key))
}

// ---- displays calling in

fn credentials(h: &HeaderMap, ip: String) -> Option<fleet::Login> {
    let get = |k, n| h.get(k)?.to_str().ok().filter(|s| s.len() == n && s.bytes().all(|c| c.is_ascii_hexdigit())).map(str::to_owned);
    Some(fleet::Login { id: get("x-cydm-id", 12)?, key: get("x-cydm-key", 66), token: get("x-cydm-token", 64), ip })
}

async fn device_socket(State(app): Hub, ConnectInfo(from): ConnectInfo<SocketAddr>, h: HeaderMap, ws: WebSocketUpgrade) -> Response {
    let Some(login) = credentials(&h, from.ip().to_string()) else { return StatusCode::BAD_REQUEST.into_response() };
    ws.max_message_size(256 * 1024).on_upgrade(move |s| fleet::serve(app, s, login))
}

/// Needs no login: whoever knows the hash of a firmware file already had the file.
async fn device_firmware(State(app): Hub, Path(sha): Path<String>, h: HeaderMap) -> Response {
    if !app.data.lock().unwrap().firmware.contains_key(&sha) {
        return StatusCode::NOT_FOUND.into_response();
    }
    match std::fs::read(app.dir.join("firmware").join(sha)) {
        Ok(mut b) => {
            // The display asks for the rest after an interruption, and for nothing else.
            let from = h.get(header::RANGE).and_then(|v| v.to_str().ok()?.strip_prefix("bytes=")?.strip_suffix('-')?.parse::<usize>().ok());
            let kind = (header::CONTENT_TYPE, "application/octet-stream".to_owned());
            match from {
                None => ([kind], b).into_response(),
                Some(n) if n < b.len() => {
                    let range = format!("bytes {n}-{}/{}", b.len() - 1, b.len());
                    (StatusCode::PARTIAL_CONTENT, [kind, (header::CONTENT_RANGE, range)], b.split_off(n)).into_response()
                }
                Some(_) => StatusCode::RANGE_NOT_SATISFIABLE.into_response(),
            }
        }
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

// ---- helpers for the forms

type Outcome = Result<String, String>;

/// Back to a page, with the result shown at its top.
fn back(to: &str, outcome: Outcome) -> Response {
    let mark = if to.contains('?') { '&' } else { '?' };
    let (key, text) = match &outcome {
        Ok(t) => ("ok", t),
        Err(t) => ("err", t),
    };
    let text: String =
        text.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    Redirect::to(&format!("{to}{mark}{key}={text}")).into_response()
}

fn online(app: &App, id: &str) -> Result<Arc<Live>, String> {
    app.live(id).ok_or_else(|| "This display is offline".into())
}

fn field<'a>(f: &'a [(String, String)], k: &str) -> &'a str {
    f.iter().find(|(n, _)| n == k).map_or("", |(_, v)| v)
}

/// Turns a submitted settings form into the values the display expects.
/// A secret left empty is left out, which keeps the stored one.
fn typed(schema: &Value, f: &[(String, String)]) -> Result<Map<String, Value>, String> {
    let mut out = Map::new();
    for s in schema.as_array().into_iter().flatten() {
        let key = s["key"].as_str().unwrap_or_default();
        let raw = field(f, key);
        let v = match s["type"].as_str().unwrap_or("text") {
            "bool" => json!(!raw.is_empty()),
            "number" => match raw.parse::<i64>() {
                Ok(n) => json!(n),
                Err(_) => json!(
                    raw.parse::<f64>()
                        .ok()
                        .filter(|n| n.is_finite())
                        .ok_or_else(|| format!("{}: not a number", s["label"].as_str().unwrap_or(key)))?
                ),
            },
            "secret" if raw.is_empty() => continue,
            _ => json!(raw.replace("\r\n", "\n")),
        };
        out.insert(key.to_owned(), v);
    }
    Ok(out)
}

// ---- fleet and one display

async fn fleet_page(State(app): Hub, Query(q): Query<HashMap<String, String>>) -> Html<String> {
    pages::fleet(&app, &q)
}

async fn approve(State(app): Hub, Path(id): Path<String>, Form(f): Fields) -> Response {
    back("/", fleet::approve(&app, &id, field(&f, "code"), field(&f, "name")).map(|_| "Display added".into()))
}

async fn device_page(State(app): Hub, Path(id): Path<String>, Query(q): Query<HashMap<String, String>>) -> Response {
    if let Some(l) = app.live(&id) {
        let _ = fleet::refresh(&app, &id, &l).await;
    }
    pages::device(&app, &id, &q).into_response()
}

async fn live_page(State(app): Hub, Path(id): Path<String>) -> Html<String> {
    pages::live(&app, &id)
}

async fn log_page(State(app): Hub, Path(id): Path<String>) -> Html<String> {
    pages::log(&app, &id)
}

async fn screen(State(app): Hub, Path(id): Path<String>) -> Response {
    let Some(l) = app.live(&id) else { return StatusCode::NOT_FOUND.into_response() };
    match l.screen_within(Duration::from_secs(2)).await {
        Some(p) => ([(header::CONTENT_TYPE, if p.starts_with(b"BM") { "image/bmp" } else { "image/png" })], p).into_response(),
        None => StatusCode::BAD_GATEWAY.into_response(),
    }
}

/// The picture is an image button, so the browser sends where it was clicked.
async fn tap(State(app): Hub, Path(id): Path<String>, Form(f): Fields) -> Response {
    let at = |k| field(&f, k).parse::<u16>().unwrap_or(0);
    if let Some(l) = app.live(&id) {
        let _ = l.order("POST", "/api/tap", &format!("x={}&y={}", at("x"), at("y")), "").await;
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    Redirect::to(&format!("/d/{id}/live")).into_response()
}

async fn run_plugin(State(app): Hub, Path(id): Path<String>, Form(f): Fields) -> Response {
    let plugin = field(&f, "plugin");
    let r = async {
        if !plugin.is_empty() && !valid_plugin_id(plugin) {
            return Err("No such plugin".into());
        }
        online(&app, &id)?.order("POST", "/api/run", &format!("id={plugin}"), "").await
    };
    back(&format!("/d/{id}"), r.await.map(|_| "The display was switched".into()))
}

async fn device_settings(State(app): Hub, Path(id): Path<String>, Form(f): Fields) -> Response {
    let int = |k| field(&f, k).parse::<u32>().unwrap_or(0);
    let on = |k| !field(&f, k).is_empty();
    let mut body =
        json!({"tz": field(&f, "tz"), "autostart": field(&f, "autostart"), "dim": int("dim"), "flip": on("flip"), "invert": on("invert")});
    if !field(&f, "brightness").is_empty() {
        body["brightness"] = int("brightness").into();
    }
    let r = async { online(&app, &id)?.order("POST", "/api/device", "", body.to_string()).await };
    back(&format!("/d/{id}?tab=settings"), r.await.map(|_| "Display settings saved".into()))
}

async fn brightness(State(app): Hub, Path(id): Path<String>, Form(f): Fields) -> Response {
    let r = async {
        let b = field(&f, "brightness").parse::<u8>().map_err(|_| "Choose a brightness")?;
        clock::perform(&app, &id, &*online(&app, &id)?, &Action::Brightness(b)).await
    };
    back(&format!("/d/{id}"), r.await.map(|_| "Brightness changed".into()))
}

/// Kept until the display is reachable, so an offline one can be named too.
async fn rename(State(app): Hub, Path(id): Path<String>, Form(f): Fields) -> Response {
    let r =
        store::valid_name(field(&f, "name")).and_then(|n| app.change(|d| d.devices.get_mut(&id).map(|d| d.rename = Some(n.to_owned()))));
    if let Some(l) = app.live(&id) {
        l.wake.notify_one();
    }
    back(&format!("/d/{id}"), r.map(|_| "Name saved".into()))
}

async fn restart(State(app): Hub, Path(id): Path<String>) -> Response {
    let r = async { online(&app, &id)?.order("POST", "/api/restart", "", "").await };
    back(&format!("/d/{id}"), r.await.map(|_| "The display is restarting".into()))
}

async fn forget(State(app): Hub, Path(id): Path<String>) -> Response {
    // Told to let go first; otherwise it would come straight back asking for approval.
    if let Some(l) = app.live(&id) {
        let _ = l.order("POST", "/api/hub", "", r#"{"url":""}"#).await;
    }
    let r = app.change(|d| d.devices.remove(&id));
    app.live.lock().unwrap().remove(&id);
    back("/", r.map(|_| "Display removed".into()))
}

async fn plugin_settings_page(
    State(app): Hub,
    Path((id, plugin)): Path<(String, String)>,
    Query(q): Query<HashMap<String, String>>,
) -> Html<String> {
    pages::plugin_settings(&app, &id, &plugin, &q)
}

async fn plugin_settings(State(app): Hub, Path((id, plugin)): Path<(String, String)>, Form(f): Fields) -> Response {
    let schema = app.data.lock().unwrap().devices.get(&id).and_then(|d| d.plugin(&plugin)).map(|p| p["settings"].clone());
    let r = async {
        let values = typed(&schema.ok_or("No such plugin")?, &f)?;
        online(&app, &id)?.order("POST", "/api/settings", &format!("id={plugin}"), json!(values).to_string()).await
    };
    match r.await {
        Ok(()) => back(&format!("/d/{id}"), Ok("Settings saved".into())),
        Err(e) => back(&format!("/d/{id}/plugin/{plugin}"), Err(e)),
    }
}

async fn to_library(State(app): Hub, Path((id, plugin)): Path<(String, String)>) -> Response {
    let r = async {
        if !valid_plugin_id(&plugin) {
            return Err("No such plugin".into());
        }
        let r = online(&app, &id)?.call("GET", "/api/plugin", &format!("id={plugin}"), "").await?;
        let source = String::from_utf8(r.body).map_err(|_| "This plugin is not valid text")?;
        if r.status != 200 {
            return Err(source);
        }
        store::check_plugin(&plugin, &source)?;
        app.change(|d| {
            d.save_plugin(&app.dir, &plugin, source)?;
            d.install(&plugin, &id, true);
            Ok(())
        })?
    };
    let r = r.await;
    app.wake_all();
    back(&format!("/d/{id}"), r.map(|_| "Copied to the library".into()))
}

async fn delete_from_device(State(app): Hub, Path((id, plugin)): Path<(String, String)>) -> Response {
    let r = async {
        if !valid_plugin_id(&plugin) {
            return Err("No such plugin".into());
        }
        online(&app, &id)?.order("DELETE", "/api/plugin", &format!("id={plugin}"), "").await?;
        app.change(|d| d.devices.get_mut(&id).map(|d| d.installed.remove(&plugin)))
    };
    back(&format!("/d/{id}"), r.await.map(|_| "Plugin deleted from this display".into()))
}

/// Installs plugins of the library. An offline display gets them when it is back.
fn give(app: &App, id: &str, plugins: &[String]) -> Outcome {
    let names = app.change(|d| {
        if !d.devices.contains_key(id) {
            return Err("No such display".to_owned());
        }
        if plugins.is_empty() || plugins.iter().any(|p| !d.plugins.contains_key(p)) {
            return Err("No such plugin".into());
        }
        plugins.iter().for_each(|p| d.install(p, id, true));
        Ok(plugins.iter().map(|p| d.about(p).name).collect::<Vec<_>>().join(", "))
    })??;
    let Some(l) = app.live(id) else { return Ok(format!("{names}: installed as soon as the display is back")) };
    // One that was refused gets another try.
    l.errors.lock().unwrap().retain(|p, _| !plugins.contains(p));
    l.wake.notify_one();
    Ok(format!("Installing {names}"))
}

async fn install_plugin(State(app): Hub, Path(id): Path<String>, Form(f): Fields) -> Response {
    back(&format!("/d/{id}"), give(&app, &id, &[field(&f, "plugin").to_owned()]))
}

/// For one that is not on the display yet, or was refused.
async fn uninstall_plugin(State(app): Hub, Path(id): Path<String>, Form(f): Fields) -> Response {
    let plugin = field(&f, "plugin");
    let r = app.change(|d| d.install(plugin, &id, false));
    if let Some(l) = app.live(&id) {
        l.errors.lock().unwrap().remove(plugin);
        l.wake.notify_one();
    }
    back(&format!("/d/{id}"), r.map(|_| "The plugin is not installed".into()))
}

async fn upload_plugins_to_device(State(app): Hub, Path(id): Path<String>, form: Multipart) -> Response {
    let r = async { give(&app, &id, &receive_plugins(&app, form).await?) };
    back(&format!("/d/{id}"), r.await)
}

fn start_update(app: &Arc<App>, id: &str, sha: &str) -> Outcome {
    online(app, id)?;
    let (new, old) = {
        let d = app.data.lock().unwrap();
        let old = d.devices.get(id).and_then(|d| d.state["version"].as_str()).unwrap_or_default().to_owned();
        (d.firmware.get(sha).ok_or("No such firmware")?.version.clone(), old)
    };
    if new == old {
        return Err(format!("This display already has version {new}"));
    }
    fleet::start_rollout(app, sha, vec![id.to_owned()])?;
    Ok(format!("Installing version {new}. This takes up to two minutes."))
}

async fn update_device(State(app): Hub, Path(id): Path<String>, Form(f): Fields) -> Response {
    let r = async {
        online(&app, &id)?;
        // The hash of a file that is here, or the tag of a release.
        let version = field(&f, "version");
        if app.data.lock().unwrap().firmware.contains_key(version) {
            return start_update(&app, &id, version);
        }
        start_update(&app, &id, &fetch_firmware(&app, version).await?.0)
    };
    back(&format!("/d/{id}?tab=firmware"), r.await)
}

async fn releases_for_device(State(app): Hub, Path(id): Path<String>) -> Response {
    back(&format!("/d/{id}?tab=firmware"), fetch_releases(&app).await)
}

async fn latest_to_device(State(app): Hub, Path(id): Path<String>) -> Response {
    let r = async {
        online(&app, &id)?;
        let (sha, version) = fetch_newest(&app).await?;
        let has = app
            .data
            .lock()
            .unwrap()
            .devices
            .get(&id)
            .is_some_and(|d| store::is_older(&version, d.state["version"].as_str().unwrap_or_default()));
        if has {
            return Err(format!("The newest release is {version}, older than what this display has"));
        }
        start_update(&app, &id, &sha)
    };
    back(&format!("/d/{id}?tab=firmware"), r.await)
}

async fn upload_to_device(State(app): Hub, Path(id): Path<String>, form: Multipart) -> Response {
    let r = async { start_update(&app, &id, &receive_firmware(&app, form).await?.0) };
    back(&format!("/d/{id}?tab=firmware"), r.await)
}

// ---- library

async fn library_page(State(app): Hub, Query(q): Query<HashMap<String, String>>) -> Html<String> {
    pages::library(&app, &q)
}

async fn plugin_page(State(app): Hub, Path(id): Path<String>, Query(q): Query<HashMap<String, String>>) -> Html<String> {
    pages::plugin(&app, &id, &q)
}

fn store_plugin(app: &App, id: &str, source: String) -> Result<(), String> {
    store::check_plugin(id, &source)?;
    app.change(|d| d.save_plugin(&app.dir, id, source))??;
    app.wake_all();
    Ok(())
}

/// Saves uploaded .lua files in the library and returns their IDs.
async fn receive_plugins(app: &App, mut form: Multipart) -> Result<Vec<String>, String> {
    let mut ids = Vec::new();
    while let Some(f) = form.next_field().await.map_err(|e| e.body_text())? {
        let name = f.file_name().unwrap_or_default().to_owned();
        let Some(id) = name.strip_suffix(".lua") else { return Err("Choose .lua files".into()) };
        let id = id.to_lowercase();
        store_plugin(app, &id, f.text().await.map_err(|e| e.body_text())?).map_err(|e| format!("{name}: {e}"))?;
        ids.push(id);
    }
    Ok(ids)
}

async fn upload_plugins(State(app): Hub, form: Multipart) -> Response {
    back("/plugins", receive_plugins(&app, form).await.map(|ids| format!("Saved: {}", ids.join(", "))))
}

async fn save_plugin(State(app): Hub, Form(f): Fields) -> Response {
    let id = field(&f, "id");
    match store_plugin(&app, id, field(&f, "source").replace("\r\n", "\n")) {
        Ok(()) => back(&format!("/plugins/{id}?tab=code"), Ok("Saved. Displays that have this plugin are updated within seconds.".into())),
        Err(e) => back("/plugins", Err(e)),
    }
}

async fn plugin_devices(State(app): Hub, Path(id): Path<String>, Form(f): Fields) -> Response {
    let wanted: Vec<&str> = f.iter().filter(|(k, _)| k == "device").map(|(_, v)| v.as_str()).collect();
    let r = app.change(|d| {
        if !d.plugins.contains_key(&id) {
            return Err("No such plugin".to_owned());
        }
        for dev in d.devices.keys().cloned().collect::<Vec<_>>() {
            d.install(&id, &dev, wanted.contains(&dev.as_str()));
        }
        Ok(())
    });
    app.wake_all();
    back(&format!("/plugins/{id}"), r.and_then(|r| r).map(|_| "Saved. Offline displays follow when they are back.".into()))
}

async fn shared_settings(State(app): Hub, Path(id): Path<String>, Form(f): Fields) -> Response {
    let schema = app.data.lock().unwrap().describe(&id).map(|p| p["settings"].clone());
    let r = schema.ok_or_else(|| "No display has installed this version yet".to_owned()).and_then(|s| typed(&s, &f)).and_then(|new| {
        app.change(|d| {
            if let Some(p) = d.plugins.get_mut(&id) {
                p.settings.extend(new);
                p.settings_rev += 1;
            }
        })
    });
    app.wake_all();
    back(&format!("/plugins/{id}"), r.map(|_| "Shared settings saved and sent to every display with this plugin".into()))
}

async fn unshare(State(app): Hub, Path(id): Path<String>) -> Response {
    let r = app.change(|d| d.plugins.get_mut(&id).map(|p| p.settings.clear()));
    back(&format!("/plugins/{id}"), r.map(|_| "Each display now keeps its own settings".into()))
}

/// On the display in the form, or on all that have it.
async fn show_everywhere(State(app): Hub, Path(id): Path<String>, Form(f): Fields) -> Response {
    let only = field(&f, "device");
    let ids: Vec<String> = {
        let d = app.data.lock().unwrap();
        d.devices.iter().filter(|(k, v)| v.plugin(&id).is_some() && (only.is_empty() || only == *k)).map(|(k, _)| k.clone()).collect()
    };
    let (done, total) = perform_on(&app, ids, &Action::Show(id.clone())).await;
    let to = if only.is_empty() { format!("/plugins/{id}") } else { format!("/plugins/{id}?on={only}") };
    back(&to, if done > 0 { Ok(format!("Now on {}", displays(done))) } else { Err(format!("None of {} can show it now", displays(total))) })
}

fn displays(n: usize) -> String {
    format!("{n} display{}", if n == 1 { "" } else { "s" })
}

/// Carries something out on several displays at the same time. Returns on how many of them it worked.
async fn perform_on(app: &Arc<App>, ids: impl IntoIterator<Item = String>, action: &Action) -> (usize, usize) {
    let mut jobs = tokio::task::JoinSet::new();
    for dev in ids {
        let (app, action) = (app.clone(), action.clone());
        jobs.spawn(async move {
            match app.live(&dev) {
                Some(l) => clock::perform(&app, &dev, &l, &action).await.is_ok(),
                None => false,
            }
        });
    }
    let all = jobs.join_all().await;
    (all.iter().filter(|ok| **ok).count(), all.len())
}

/// Something for the displays chosen in the overview, now.
async fn together(State(app): Hub, Form(f): Fields) -> Response {
    let r = async {
        let ids: Vec<String> = f.iter().filter(|(k, _)| k == "device").map(|(_, v)| v.clone()).collect();
        if ids.is_empty() {
            return Err("Choose at least one display".to_owned());
        }
        if field(&f, "action") == "update" {
            let (sha, old) = {
                let d = app.data.lock().unwrap();
                let old: Vec<_> = ids.into_iter().filter(|i| d.devices.get(i).is_some_and(|v| d.update_for(v).is_some())).collect();
                let sha = old.first().and_then(|i| d.update_for(&d.devices[i])).map(|(sha, _)| sha.clone());
                (sha.ok_or("These displays already have the newest firmware on the hub")?, old)
            };
            let n = displays(old.len());
            fleet::start_rollout(&app, &sha, old)?;
            return Ok(format!("Updating {n}. The Firmware page shows how far it is."));
        }
        let (done, total) = perform_on(&app, ids, &action(&f)?).await;
        let text = format!("Done on {done} of {}", displays(total));
        if done > 0 { Ok(text) } else { Err(text) }
    };
    back("/", r.await)
}

async fn delete_plugin(State(app): Hub, Path(id): Path<String>) -> Response {
    let r = app.change(|d| {
        d.delete_plugin(&app.dir, &id)?;
        for dev in d.devices.keys().cloned().collect::<Vec<_>>() {
            d.install(&id, &dev, false);
        }
        Ok(())
    });
    app.wake_all();
    back("/plugins", r.and_then(|r| r).map(|_| "Plugin deleted from the library and the displays".into()))
}

// ---- schedules and activity

async fn rotation(State(app): Hub, Path(id): Path<String>, Form(f): Fields) -> Response {
    let r = async {
        let plugins: Vec<String> = f.iter().filter(|(k, v)| k == "plugin" && valid_plugin_id(v)).map(|(_, v)| v.clone()).collect();
        if plugins.is_empty() {
            app.change(|d| d.devices.get_mut(&id).map(|d| d.rotation = None))?;
            return Ok("Rotation is off".to_owned());
        }
        if plugins.len() < 2 {
            return Err("Choose at least two plugins, or none to turn it off".into());
        }
        let minutes = field(&f, "minutes").parse().ok().filter(|m| (1..=1440).contains(m)).ok_or("Choose 1 to 1440 minutes")?;
        let first = plugins[0].clone();
        let shown = app.change(|d| {
            let d = d.devices.get_mut(&id)?;
            let shown = d.state["active"].as_str().is_some_and(|a| plugins.iter().any(|p| p == a));
            d.rotation = Some(Rotation { plugins, minutes });
            Some(shown)
        })?;
        // It only turns while one of its plugins is on screen.
        if shown == Some(false)
            && let Some(l) = app.live(&id)
        {
            clock::perform(&app, &id, &l, &Action::Show(first)).await?;
        }
        Ok("Rotation is on".into())
    };
    back(&format!("/d/{id}?tab=settings"), r.await)
}

async fn schedules_page(State(app): Hub, Query(q): Query<HashMap<String, String>>) -> Html<String> {
    pages::schedules(&app, &q)
}

async fn activity_page(State(app): Hub, Query(q): Query<HashMap<String, String>>) -> Html<String> {
    pages::activity(&app, &q)
}

fn schedule(f: &[(String, String)]) -> Result<Schedule, String> {
    let all = |k: &str| f.iter().filter(|(n, _)| n == k).map(|(_, v)| v.clone()).collect::<Vec<_>>();
    let minute = field(f, "time")
        .split_once(':')
        .and_then(|(h, m)| Some((h.parse::<u16>().ok().filter(|h| *h < 24)?, m.parse::<u16>().ok().filter(|m| *m < 60)?)))
        .map(|(h, m)| h * 60 + m)
        .ok_or("Choose a time")?;
    let days = all("day").iter().filter_map(|d| d.parse::<u8>().ok().filter(|d| *d < 7)).fold(0, |a, d| a | 1 << d);
    let devices: std::collections::BTreeSet<String> = all("device").into_iter().collect();
    let action = action(f)?;
    if days == 0 || devices.is_empty() {
        return Err("Choose at least one day and one display".into());
    }
    Ok(Schedule { id: rand::random::<u32>().into(), minute, days, devices, action, created: now(), done: Default::default() })
}

/// What pages::actions() offers.
fn action(f: &[(String, String)]) -> Result<Action, String> {
    Ok(match field(f, "action") {
        "restart" => Action::Restart,
        "brightness" => {
            let p =
                field(f, "brightness").parse::<u32>().ok().filter(|p| (2..=100).contains(p)).ok_or("Choose a brightness of 2 to 100 %")?;
            Action::Brightness((p * 255 / 100) as u8)
        }
        "home" => Action::Show(String::new()),
        a => Action::Show(a.strip_prefix("show:").filter(|p| valid_plugin_id(p)).ok_or("Choose what to do")?.to_owned()),
    })
}

async fn add_schedule(State(app): Hub, Form(f): Fields) -> Response {
    let r = schedule(&f).and_then(|s| app.change(|d| d.schedules.push(s)));
    back("/schedules", r.map(|_| "Schedule added".into()))
}

async fn run_schedule(State(app): Hub, Path(id): Path<u64>) -> Response {
    let found = app.data.lock().unwrap().schedules.iter().find(|s| s.id == id).map(|s| (s.action.clone(), s.devices.clone()));
    let Some((action, devices)) = found else { return back("/schedules", Err("No such schedule".into())) };
    let (done, total) = perform_on(&app, devices, &action).await;
    back("/schedules", Ok(format!("Done on {done} of {}", displays(total))))
}

async fn delete_schedule(State(app): Hub, Path(id): Path<u64>) -> Response {
    back("/schedules", app.change(|d| d.schedules.retain(|s| s.id != id)).map(|_| "Schedule deleted".into()))
}

// ---- firmware

async fn firmware_page(State(app): Hub, Query(q): Query<HashMap<String, String>>) -> Html<String> {
    pages::firmware(&app, &q)
}

/// Saves an uploaded firmware file and returns its hash and version.
async fn receive_firmware(app: &App, mut form: Multipart) -> Result<(String, String), String> {
    let f = form.next_field().await.map_err(|e| e.body_text())?.ok_or("Choose a firmware file")?;
    keep_firmware(app, &f.bytes().await.map_err(|e| e.body_text())?)
}

/// Asks GitHub which versions there are.
async fn fetch_releases(app: &Arc<App>) -> Outcome {
    let url = app.releases.clone();
    let list = tokio::task::spawn_blocking(move || github::releases(&url)).await.map_err(|e| e.to_string())??;
    let text = list.first().map_or("There are no versions on GitHub".into(), |r| format!("The newest version on GitHub is {}", r.version));
    app.change(|d| d.releases = Releases { checked: now(), list })?;
    Ok(text)
}

/// Downloads a release, unless its file is here already, and returns its hash and version.
async fn fetch_firmware(app: &Arc<App>, tag: &str) -> Result<(String, String), String> {
    let (release, kept) = {
        let d = app.data.lock().unwrap();
        let r = d.releases.list.iter().find(|r| r.tag == tag).ok_or("No such version")?;
        (r.clone(), d.kept(r).cloned())
    };
    if let Some(sha) = kept {
        return Ok((sha, release.version));
    }
    let bin = tokio::task::spawn_blocking(move || github::firmware(&release)).await.map_err(|e| e.to_string())??;
    keep_firmware(app, &bin)
}

async fn fetch_newest(app: &Arc<App>) -> Result<(String, String), String> {
    fetch_releases(app).await?;
    let tag = app.data.lock().unwrap().releases.list.iter().find(|r| !r.early).map(|r| r.tag.clone());
    fetch_firmware(app, &tag.ok_or("There is no release on GitHub yet")?).await
}

fn keep_firmware(app: &App, bin: &[u8]) -> Result<(String, String), String> {
    let version = store::firmware_version(bin)?;
    let sha = sha256(bin);
    store::write_private(&app.dir.join("firmware").join(&sha), bin).map_err(|e| format!("Could not save: {e}"))?;
    app.change(|d| d.firmware.insert(sha.clone(), Firmware { version: version.clone(), size: bin.len(), added: now() }))?;
    Ok((sha, version))
}

async fn upload_firmware(State(app): Hub, form: Multipart) -> Response {
    back("/firmware", receive_firmware(&app, form).await.map(|(_, version)| format!("Version {version} is ready to install")))
}

async fn latest_firmware(State(app): Hub) -> Response {
    back("/firmware", fetch_newest(&app).await.map(|(_, version)| format!("The newest version is {version}. It is ready to install.")))
}

async fn check_releases(State(app): Hub) -> Response {
    back("/firmware", fetch_releases(&app).await)
}

async fn get_release(State(app): Hub, Form(f): Fields) -> Response {
    back("/firmware", fetch_firmware(&app, field(&f, "tag")).await.map(|(_, version)| format!("Version {version} is ready to install")))
}

async fn install_firmware(State(app): Hub, Path(sha): Path<String>, Form(f): Fields) -> Response {
    let ids = f.into_iter().filter(|(k, _)| k == "device").map(|(_, v)| v).collect();
    back("/firmware", fleet::start_rollout(&app, &sha, ids).map(|_| "The update has started".into()))
}

async fn delete_firmware(State(app): Hub, Path(sha): Path<String>) -> Response {
    let r = app.change(|d| d.firmware.remove(&sha).is_some()).map(|known| {
        if known {
            let _ = std::fs::remove_file(app.dir.join("firmware").join(&sha));
        }
        "Firmware deleted".into()
    });
    back("/firmware", r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forms_from_other_sites_are_refused() {
        let h = |origin: Option<&str>| {
            let mut h = HeaderMap::new();
            h.insert(header::HOST, "hub:8080".parse().unwrap());
            if let Some(o) = origin {
                h.insert(header::ORIGIN, o.parse().unwrap());
            }
            same_origin(&h)
        };
        assert!(h(None) && h(Some("http://hub:8080")));
        assert!(!h(Some("http://evil")) && !h(Some("null")) && !h(Some("http://hub:8080.evil")));
    }

    #[test]
    fn settings_get_their_types_and_empty_secrets_are_kept() {
        let schema = json!([{"key":"n","type":"number","label":"N"},{"key":"b","type":"bool"},{"key":"s","type":"secret"},{"key":"t","type":"lines"}]);
        let f = |n: &str| vec![("n".to_owned(), n.to_owned()), ("t".to_owned(), "a\r\nb".to_owned())];
        assert_eq!(json!(typed(&schema, &f("5")).unwrap()), json!({"n":5,"b":false,"t":"a\nb"}));
        assert!(typed(&schema, &f("x")).is_err());
    }
}
