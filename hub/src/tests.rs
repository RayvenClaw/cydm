// Copyright (C) 2026 RayvenClaw
// SPDX-License-Identifier: GPL-3.0-only
//! The real server with a simulated display on the other end of the socket.

use crate::{App, clock, fleet, store, web};
use futures_util::{SinkExt, StreamExt};
use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::sleep;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

const ID: &str = "5c013b000001";

struct Hub {
    app: Arc<App>,
    addr: String,
}

impl Hub {
    async fn start() -> Hub {
        Hub::start_with("").await
    }

    /// `releases` is where it looks for released versions.
    async fn start_with(releases: &str) -> Hub {
        let dir = std::env::temp_dir().join(format!("cydm-hub-{}", store::hex(&rand::random::<[u8; 8]>())));
        let mut app = App::new(dir, "secret".into()).unwrap();
        Arc::get_mut(&mut app).unwrap().releases = releases.to_owned();
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap().to_string();
        tokio::spawn(web::serve(l, app.clone()));
        Hub { app, addr }
    }

    async fn http(&self, method: &str, path: &str, headers: &str, body: &[u8]) -> (u16, String) {
        let mut s = TcpStream::connect(&self.addr).await.unwrap();
        let head = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Length: {}\r\n{headers}\r\n",
            self.addr,
            body.len()
        );
        s.write_all(head.as_bytes()).await.unwrap();
        s.write_all(body).await.unwrap();
        let mut out = Vec::new();
        s.read_to_end(&mut out).await.unwrap();
        let out = String::from_utf8_lossy(&out).into_owned();
        (out[9..12].parse().unwrap(), out)
    }

    async fn admin(&self, path: &str, form: &str) -> String {
        let h = "Authorization: Bearer secret\r\nContent-Type: application/x-www-form-urlencoded\r\n";
        let (code, text) =
            self.http(if form == "GET" { "GET" } else { "POST" }, path, h, if form == "GET" { b"" } else { form.as_bytes() }).await;
        assert!(code == 200 || code == 303, "{path}: {text}");
        assert!(!text.contains("?err="), "{path}: {text}");
        text
    }
}

fn firmware(version: &str) -> Vec<u8> {
    let mut b = vec![0u8; 64];
    b[0] = 0xE9;
    b.extend_from_slice(format!("CYDM-FIRMWARE-VERSION={version};").as_bytes());
    b
}

/// Answers like GitHub, with one release for each version. The file of 6.6.6 is not what the list says.
async fn github(versions: &[&str]) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = format!("http://{}", l.local_addr().unwrap());
    let release = |v: &&str| {
        let sha = store::sha256(&if *v == "6.6.6" { vec![] } else { firmware(v) });
        json!({"tag_name": format!("v{v}"), "html_url": format!("https://github.com/x/{v}"), "draft": false, "prerelease": v.contains('-'),
            "published_at": "2026-12-28T19:48:56Z", "assets": [
                {"name": "cyd-m-full.bin", "size": 9, "browser_download_url": "http://127.0.0.1:1/", "digest": null},
                {"name": "firmware.bin", "size": 2048, "browser_download_url": format!("{addr}/{v}"), "digest": format!("sha256:{sha}")}]})
    };
    let mut list: Vec<Value> = versions.iter().map(release).collect();
    list.push(json!({"tag_name": "v0.1", "html_url": "https://github.com/x/0.1", "prerelease": false, "published_at": null, "assets": []}));
    let list = Value::from(list).to_string();
    let app = axum::Router::new()
        .route("/", axum::routing::get(async move || list))
        .route("/{version}", axum::routing::get(async |v: axum::extract::Path<String>| firmware(&v)));
    tokio::spawn(async move { axum::serve(l, app).await });
    addr
}

async fn until(what: &str, mut ok: impl FnMut() -> bool) {
    for _ in 0..400 {
        if ok() {
            return;
        }
        sleep(Duration::from_millis(20)).await;
    }
    panic!("timed out: {what}");
}

fn key(n: u8) -> SigningKey {
    SigningKey::from_slice(&[n; 32]).unwrap()
}

fn public(k: &SigningKey) -> String {
    store::hex(k.verifying_key().to_sec1_point(true).as_bytes())
}

/// `None` signs in with the token only, as firmware 1.1 does.
#[derive(Clone)]
struct Keys {
    present: Option<SigningKey>,
    sign: SigningKey,
    token: Option<String>,
}

/// Answers like the firmware does. Returns when the hub hangs up or an update "restarts" it.
async fn display(addr: &str, keys: Keys, state: Arc<Mutex<Value>>, seen: Arc<Mutex<Vec<String>>>) {
    let mut req = format!("ws://{addr}/device/ws").into_client_request().unwrap();
    req.headers_mut().insert("X-CYDM-Id", ID.parse().unwrap());
    if let Some(k) = &keys.present {
        req.headers_mut().insert("X-CYDM-Key", public(k).parse().unwrap());
    }
    if let Some(t) = &keys.token {
        req.headers_mut().insert("X-CYDM-Token", t.parse().unwrap());
    }
    let (mut ws, _) = tokio_tungstenite::connect_async(req).await.unwrap();
    while let Some(Ok(m)) = ws.next().await {
        let Message::Binary(b) = m else { continue };
        let cut = b.iter().position(|&c| c == b'\n').unwrap();
        let q: Value = serde_json::from_slice(&b[..cut]).unwrap();
        let body = String::from_utf8_lossy(&b[cut + 1..]).into_owned();
        if let Some(nonce) = q["nonce"].as_str() {
            let sig: Signature = keys.sign.sign(format!("CYDM-HUB-1\n{ID}\n{nonce}").as_bytes());
            let name = state.lock().unwrap()["device"]["name"].clone();
            ws.send(Message::Ping(Default::default())).await.unwrap(); // as the firmware does when it reconnects
            ws.send(Message::Text(json!({"proof": store::hex(&sig.to_bytes()), "name": name}).to_string().into())).await.unwrap();
            let code = store::sha256(format!("{}{nonce}", public(keys.present.as_ref().unwrap())).as_bytes())[..6].to_uppercase();
            seen.lock().unwrap().push(format!("code {code}"));
            continue;
        }
        if let Some(h) = q["hello"].as_str() {
            seen.lock().unwrap().push(format!("hello {h}"));
            continue;
        }
        let what = format!("{} {} {}", q["method"].as_str().unwrap(), q["path"].as_str().unwrap(), q["query"].as_str().unwrap());
        let mut restart = false;
        let (status, answer) = match what.as_str() {
            w if w.starts_with("GET /api/state") => {
                let mut s = state.lock().unwrap().clone();
                if !s["plugins_rev"].is_null() && w.ends_with(&format!("plugins={}", s["plugins_rev"].as_str().unwrap())) {
                    s.as_object_mut().unwrap().remove("plugins");
                }
                (200, s.to_string())
            }
            "POST /api/device " => {
                state.lock().unwrap()["device"]["name"] = serde_json::from_str::<Value>(&body).unwrap()["name"].clone();
                (200, "ok".into())
            }
            w if w.starts_with("GET /api/log") => (200, json!({"next": 1, "lines": ["<b>booted</b>"]}).to_string()),
            w if w.starts_with("POST /api/plugin id=big&at=") => {
                let mut s = state.lock().unwrap();
                let have = s["staged"].as_str().unwrap_or("").to_owned();
                assert!(w.ends_with(&format!("at={}", have.len())) && body.len() <= 8192);
                s["staged"] = (have + &body).into();
                (200, "ok".into())
            }
            w if w.starts_with("POST /api/plugin id=big&size=") => {
                let mut s = state.lock().unwrap();
                let all = s["staged"].take().as_str().unwrap_or("").to_owned();
                assert!(w.ends_with(&format!("size={}", all.len())));
                s["plugins"].as_array_mut().unwrap().push(json!({"id":"big","hash":store::sha256(all.as_bytes()),"name":"Big","error":""}));
                s["plugins_rev"] = "big".into();
                (200, "ok".into())
            }
            "POST /api/plugin id=bad" => (400, "bad:1: syntax error".into()),
            "POST /api/plugin id=ping" => {
                let schema = json!([{"key":"host","label":"Host","type":"text","default":"1.1.1.1"},{"key":"tok","label":"Token","type":"secret","default":""}]);
                state.lock().unwrap()["plugins"] = json!([{"id":"ping","hash":store::sha256(body.as_bytes()),"name":"Ping","version":"1","description":"","error":"","settings":schema,"values":{},"secrets":[]}]);
                (200, "ok".into())
            }
            "DELETE /api/plugin id=ping" => {
                state.lock().unwrap()["plugins"] = json!([]);
                (200, "ok".into())
            }
            "GET /api/screen.bmp " => (200, "BM....\u{7}\0\0\0picture".into()),
            "GET /api/screen.bmp have=7" => (200, String::new()),
            "POST /api/pull " => {
                restart = true;
                (200, "ok".into())
            }
            _ => (200, "ok".into()),
        };
        if q["method"] != "GET" {
            seen.lock().unwrap().push(format!("{what} {body}"));
        }
        ws.send(Message::Text(
            json!({"id": q["id"], "status": status, "type": if what.contains(".bmp") { "image/bmp" } else { "x" }}).to_string().into(),
        ))
        .await
        .unwrap();
        ws.send(Message::Binary(answer.into_bytes().into())).await.unwrap();
        ws.send(Message::Text(json!({"id": q["id"], "end": true}).to_string().into())).await.unwrap();
        if restart {
            return;
        }
    }
}

#[tokio::test]
async fn a_display_from_first_contact_to_firmware_update() {
    let hub = Hub::start().await;
    let state = Arc::new(Mutex::new(
        json!({"version":"1.0.0","uptime":100,"active":"","device":{"name":"<i>Kitchen</i>","width":320,"height":240},"plugins":[]}),
    ));
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let has = |s: &str| seen.lock().unwrap().iter().any(|l| l.contains(s));
    let connect = |keys: Keys| {
        let (a, s, l) = (hub.addr.clone(), state.clone(), seen.clone());
        tokio::spawn(async move { display(&a, keys, s, l).await })
    };
    let own = Keys { present: Some(key(1)), sign: key(1), token: None };

    // Nothing without a login, and nothing for a display nobody approved
    assert_eq!(hub.http("GET", "/", "", b"").await.0, 303);
    assert_eq!(hub.http("GET", "/plugins", "Authorization: Bearer wrong\r\n", b"").await.0, 401);
    connect(Keys { sign: key(2), ..own.clone() }).await.unwrap();
    assert!(hub.app.pending.lock().unwrap().is_empty(), "a key somebody else owns is not even offered for approval");
    connect(own.clone());
    until("pending", || !hub.app.pending.lock().unwrap().is_empty()).await;
    let code = hub.app.pending.lock().unwrap()[ID].code.clone();
    assert!(has(&format!("code {code}")), "both sides show the same code");
    assert!(hub.admin("/", "GET").await.contains(&code));
    assert!(hub.app.live(ID).is_none());
    let (_, r) = hub
        .http(
            "POST",
            &format!("/approve/{ID}"),
            "Authorization: Bearer secret\r\nContent-Type: application/x-www-form-urlencoded\r\n",
            b"code=000000",
        )
        .await;
    assert!(r.contains("?err="), "a stale code must not approve");
    hub.admin(&format!("/approve/{ID}"), &format!("code={code}&name=%3Ci%3EHall")).await;
    until("state", || hub.app.data.lock().unwrap().devices.get(ID).is_some_and(|d| d.state["version"] == "1.0.0")).await;

    // Names and logs come from displays and are escaped
    until("name", || has(r#"POST /api/device  {"name":"<i>Hall"}"#)).await;
    let page = hub.admin(&format!("/d/{ID}"), "GET").await;
    assert!(page.contains("&lt;i&gt;Hall") && !page.contains("<i>Hall"));
    until("log", || !hub.app.live(ID).unwrap().log.lock().unwrap().is_empty()).await;
    assert!(hub.admin(&format!("/d/{ID}/log"), "GET").await.contains("&lt;b&gt;booted"));

    // An unchanged picture is sent to the browser again without fetching it from the display
    for _ in 0..2 {
        assert!(hub.admin(&format!("/d/{ID}/screen"), "GET").await.ends_with("picture"));
    }

    // Library to display, including a plugin the display refuses
    hub.admin("/plugins/save", "id=ping&source=return+1").await;
    hub.admin("/plugins/save", "id=bad&source=oops").await;
    hub.admin("/plugins/bad/devices", &format!("device={ID}")).await;
    hub.admin("/plugins/ping/devices", &format!("device={ID}")).await;
    until("plugin", || has("POST /api/plugin id=ping return 1")).await;
    until("refusal", || hub.app.live(ID).unwrap().errors.lock().unwrap().contains_key("bad")).await;
    until("details", || hub.app.data.lock().unwrap().describe("ping").is_some()).await;
    hub.admin("/plugins/ping/settings", "host=9.9.9.9&tok=hush").await;
    until("settings", || has(r#"POST /api/settings id=ping {"host":"9.9.9.9","tok":"hush"}"#)).await;
    assert!(!hub.admin("/plugins/ping", "GET").await.contains("hush"), "secrets never reach the browser");
    let refused = seen.lock().unwrap().iter().filter(|l| l.contains("id=bad")).count();
    assert_eq!(refused, 1, "a refused plugin is not sent again and again");

    // Another key for the same ID waits for approval and does not disturb the real one
    connect(Keys { present: Some(key(3)), sign: key(3), token: None });
    until("impostor", || !hub.app.pending.lock().unwrap().is_empty()).await;
    assert!(hub.admin("/", "GET").await.contains("different key") && hub.app.live(ID).is_some());

    // Firmware: done once the new version has been up long enough
    let mut bin = vec![0u8; 64];
    bin[0] = 0xE9;
    bin.extend_from_slice(b"CYDM-FIRMWARE-VERSION=2.0.0;");
    let sha = store::sha256(&bin);
    let mut form = b"--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"f.bin\"\r\n\r\n".to_vec();
    form.extend_from_slice(&bin);
    form.extend_from_slice(b"\r\n--B--\r\n");
    let (_, r) =
        hub.http("POST", "/firmware", "Authorization: Bearer secret\r\nContent-Type: multipart/form-data; boundary=B\r\n", &form).await;
    assert!(r.contains("?ok="), "{r}");
    let get = async |path: &str| hub.http("GET", &format!("/device/firmware/{path}"), "", b"").await.0;
    assert_eq!((get(&sha).await, get("..%2Fhub.json").await), (200, 404));
    let rest = async |range: &str| hub.http("GET", &format!("/device/firmware/{sha}"), &format!("Range: bytes={range}\r\n"), b"").await;
    let (code, r) = rest("80-").await;
    assert!(code == 206 && r.contains("content-range: bytes 80-91/92") && r.ends_with("\r\n\r\nRSION=2.0.0;"), "{r}");
    assert_eq!(rest("92-").await.0, 416);
    hub.admin(&format!("/firmware/{sha}/install"), &format!("device={ID}")).await;
    until("pull", || has(&format!("/device/firmware/{sha}"))).await;
    until("restart", || hub.app.live(ID).is_none()).await;
    let old = connect(own.clone());
    until("short return of the old version", || hub.app.live(ID).is_some()).await;
    sleep(Duration::from_millis(2500)).await;
    old.abort();
    until("actual restart", || hub.app.live(ID).is_none()).await;
    state.lock().unwrap()["version"] = "2.0.0".into();
    connect(own.clone());
    until("rollout", || !hub.app.rollout.lock().unwrap().as_ref().unwrap().running).await;
    assert!(hub.admin("/firmware", "GET").await.contains("Done"));

    // Taken out of the library: gone from the display too, and all of it survives a restart
    let file = hub.app.dir.join("plugins/ping.lua");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "return 1");
    hub.admin("/plugins/ping/delete", "").await;
    assert!(!file.exists());
    until("removal", || has("DELETE /api/plugin id=ping")).await;
    let again = store::Data::load(&hub.app.dir).unwrap();
    assert!(again.devices.contains_key(ID) && again.plugins.contains_key("bad") && !again.plugins.contains_key("ping"));
    std::fs::remove_dir_all(&hub.app.dir).unwrap();
}

#[tokio::test]
async fn a_display_moves_from_token_to_key_and_can_be_named_offline() {
    let hub = Hub::start().await;
    let state = Arc::new(Mutex::new(
        json!({"version":"1.1.3","uptime":30,"device":{"name":"Old"},"plugins_rev":"7","plugins":[{"id":"ping","hash":""}]}),
    ));
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let token = "a".repeat(64);
    let device = store::Device { token_hash: store::sha256(token.as_bytes()), ..Default::default() };
    hub.app.change(|d| d.devices.insert(ID.into(), device)).unwrap();
    hub.admin(&format!("/d/{ID}/name"), "name=Desk").await;
    assert!(hub.admin("/", "GET").await.contains("Desk"));

    let connect = |keys: Keys| {
        let (a, s, l) = (hub.addr.clone(), state.clone(), seen.clone());
        tokio::spawn(async move { display(&a, keys, s, l).await })
    };
    let stored = |f: fn(&store::Device) -> bool| f(&hub.app.data.lock().unwrap().devices[ID]);
    let old = Keys { present: None, sign: key(1), token: Some(token.clone()) };
    let first = connect(old.clone());
    until("name", || state.lock().unwrap()["device"]["name"] == "Desk" && stored(|d| d.rename.is_none())).await;
    first.abort();

    // The new firmware brings a key. Until it is confirmed, a rollback to the token must still work.
    let new = Keys { present: Some(key(1)), ..old.clone() };
    let second = connect(new.clone());
    until("key", || stored(|d| !d.key.is_empty() && !d.token_hash.is_empty())).await;
    second.abort();
    until("gone", || hub.app.live(ID).is_none()).await;
    state.lock().unwrap()["uptime"] = 500.into();
    connect(new);
    until("token forgotten", || stored(|d| d.token_hash.is_empty())).await;
    // The second answer left the plugins out, because their revision was known.
    fleet::refresh(&hub.app, ID, &hub.app.live(ID).unwrap()).await.unwrap();
    assert!(stored(|d| d.plugin("ping").is_some()));

    // From now on the token is worth nothing.
    connect(old).await.unwrap();
    assert!(hub.app.pending.lock().unwrap().is_empty() && hub.app.live(ID).is_some());
    std::fs::remove_dir_all(&hub.app.dir).unwrap();
}

#[tokio::test]
async fn a_login_survives_a_restart_but_not_a_new_password() {
    let hub = Hub::start().await;
    let (code, r) = hub.http("POST", "/login", "Content-Type: application/x-www-form-urlencoded\r\n", b"password=secret").await;
    assert_eq!(code, 303);
    let cookie = r.lines().find_map(|l| l.strip_prefix("set-cookie: ")).unwrap().split(';').next().unwrap();
    let cookie = format!("Cookie: {cookie}\r\n");
    assert_eq!(hub.http("GET", "/", &cookie, b"").await.0, 200);
    let open = async |password: &str| {
        let app = App::new(hub.app.dir.clone(), password.into()).unwrap();
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let again = Hub { addr: l.local_addr().unwrap().to_string(), app: app.clone() };
        tokio::spawn(web::serve(l, app));
        again.http("GET", "/", &cookie, b"").await.0
    };
    assert_eq!((open("secret").await, open("changed").await), (200, 303));
    hub.http("POST", "/logout", &cookie, b"").await;
    assert_eq!((hub.http("GET", "/", &cookie, b"").await.0, open("secret").await), (303, 303));
    std::fs::remove_dir_all(&hub.app.dir).unwrap();
}

#[tokio::test]
async fn schedules_rotation_and_events() {
    let hub = Hub::start().await;
    let plugin = |id: &str, error: &str| json!({"id": id, "name": id, "error": error, "settings": []});
    let state =
        Arc::new(Mutex::new(json!({"version": "1.3.4", "uptime": 5000, "restart": "power on", "active": "", "rssi": -60, "heap": 100000,
        "device": {"name": "Desk", "tz": "UTC0"}, "plugins_rev": "1", "plugins": [plugin("a", ""), plugin("b", "")]})));
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let count = |s: &str| seen.lock().unwrap().iter().filter(|l| l.contains(s)).count();
    let k = key(1);
    let device = store::Device { key: public(&k), ..Default::default() };
    hub.app.change(|d| d.devices.insert(ID.into(), device)).unwrap();
    let connect = || {
        let (a, s, l) = (hub.addr.clone(), state.clone(), seen.clone());
        let keys = Keys { present: Some(k.clone()), sign: k.clone(), token: None };
        tokio::spawn(async move { display(&a, keys, s, l).await })
    };
    let first = connect();
    until("state", || hub.app.data.lock().unwrap().devices[ID].plugin("b").is_some()).await;
    let refresh = async || fleet::refresh(&hub.app, ID, &hub.app.live(ID).unwrap()).await.unwrap();
    let events = || hub.app.data.lock().unwrap().events.iter().map(|e| (e.bad, e.text.clone())).collect::<Vec<_>>();

    // Rotation: starts with the first, goes on when the time is over, waits while something else is shown
    hub.admin(&format!("/d/{ID}/rotation"), "plugin=a&plugin=b&minutes=2").await;
    assert_eq!(count("POST /api/run id=a"), 1);
    let t = store::now();
    state.lock().unwrap()["active"] = "a".into();
    refresh().await;
    clock::tick(&hub.app, t, true);
    clock::tick(&hub.app, t + 119, true);
    sleep(Duration::from_millis(200)).await;
    assert_eq!(count("POST /api/run id=b"), 0);
    clock::tick(&hub.app, t + 120, true);
    until("next plugin", || count("POST /api/run id=b") == 1).await;
    state.lock().unwrap()["active"] = "other".into();
    refresh().await;
    clock::tick(&hub.app, t + 500, true);
    clock::tick(&hub.app, t + 1000, true);
    sleep(Duration::from_millis(200)).await;
    assert_eq!(count("POST /api/run"), 2);
    assert!(hub.admin(&format!("/d/{ID}?tab=activity"), "GET").await.contains("Last 24 hours"));

    // A schedule for the next minute, carried out once
    let due = (t / 60 + 1) * 60;
    let time = format!("{:02}%3A{:02}", due / 3600 % 24, due / 60 % 60);
    let days = (0..7).map(|d| format!("&day={d}")).collect::<String>();
    hub.admin("/schedules", &format!("time={time}&action=brightness&brightness=20&device={ID}{days}")).await;
    assert!(hub.admin("/schedules", "GET").await.contains("Brightness 20 %"));
    clock::tick(&hub.app, due, true);
    clock::tick(&hub.app, due + 5, true);
    until("brightness", || count(r#"POST /api/device  {"brightness":51}"#) == 1).await;
    sleep(Duration::from_millis(200)).await;
    assert_eq!(count("brightness"), 1);

    // The plugin to start with is offered once the firmware knows about it, also when it is missing at the moment
    let page = async || hub.admin(&format!("/d/{ID}?tab=settings"), "GET").await;
    assert!(!page().await.contains("Start with"));
    for (auto, shown) in [("b", r#"<option value="b" selected>b<"#), ("gone", r#"<option value="gone" selected>gone (missing)<"#)] {
        state.lock().unwrap()["device"]["autostart"] = auto.into();
        refresh().await;
        assert!(page().await.contains(shown));
    }
    hub.admin(&format!("/d/{ID}/device"), "autostart=a&brightness=99&tz=UTC0").await;
    assert_eq!(count(r#""autostart":"a""#), 1);

    // A large plugin goes to a display as soon as that has a card, and then in parts
    let big = format!("return {{}} --{}", "x".repeat(40_000));
    hub.admin("/plugins/save", &format!("id=big&source={}", big.replace(' ', "+").replace('{', "%7B").replace('}', "%7D"))).await;
    hub.admin("/plugins/big/devices", &format!("device={ID}")).await;
    let refused = || hub.app.live(ID).unwrap().errors.lock().unwrap().get("big").is_some_and(|e| e.1.contains("SD card"));
    until("too large", refused).await;
    state.lock().unwrap()["storage"] = json!({"card_mb": 30000, "limit": 131072});
    refresh().await;
    hub.app.wake_all();
    until("in parts", || hub.app.data.lock().unwrap().devices[ID].plugin("big").is_some()).await;
    assert!(!refused() && hub.admin(&format!("/d/{ID}"), "GET").await.contains("SD card, 29.3 GB"));
    hub.admin("/plugins/big/devices", "").await;

    // An error is noted once, a crash too, and going away only after a while
    state.lock().unwrap()["plugins"] = json!([plugin("a", "oops"), plugin("b", "")]);
    state.lock().unwrap()["plugins_rev"] = "2".into();
    refresh().await;
    refresh().await;
    assert_eq!(events(), [(true, "a stopped: oops".to_owned())]);
    state.lock().unwrap()["uptime"] = 3.into();
    state.lock().unwrap()["restart"] = "crash".into();
    refresh().await;
    refresh().await;
    assert_eq!(events()[1..], [(true, "Restarted: crash".to_owned())]);
    first.abort();
    until("gone", || hub.app.live(ID).is_none()).await;
    clock::tick(&hub.app, store::now() + 60, true);
    clock::tick(&hub.app, store::now() + 200, false);
    assert_eq!(events().len(), 2, "a short absence, or one right after the hub started, is not news");
    clock::tick(&hub.app, store::now() + 200, true);
    clock::tick(&hub.app, store::now() + 300, true);
    connect();
    until("back", || hub.app.live(ID).is_some()).await;
    clock::tick(&hub.app, store::now() + 300, true);
    let last: Vec<String> = events()[2..].iter().map(|e| e.1.clone()).collect();
    assert_eq!(last, ["Went offline", "Back online after 5 min"]);
    assert!(hub.admin("/activity", "GET").await.contains("Restarted: crash"));
    std::fs::remove_dir_all(&hub.app.dir).unwrap();
}

#[tokio::test]
async fn lists_can_be_searched() {
    let hub = Hub::start().await;
    let device = |name: &str, plugin: &str| {
        let state = json!({"device": {"name": name}, "plugins": [{"id": plugin, "hash": store::sha256(b"return 1"), "name": plugin, "description": "Shows <things>", "error": "", "settings": []}]});
        store::Device { state, installed: [(plugin.to_owned(), 0)].into(), ..Default::default() }
    };
    let event = |bad, text: &str| store::Event { at: store::now(), device: ID.into(), bad, text: text.into() };
    hub.app
        .change(|d| {
            d.devices.insert(ID.into(), device("Kitchen", "ping"));
            d.devices.insert("5c013b000002".into(), device("Desk", "weather"));
            d.events.extend([event(true, "Restarted: crash"), event(false, "Updated to 2.0.0")]);
        })
        .unwrap();
    hub.admin("/plugins/save", "id=ping&source=return+1").await;
    hub.admin("/plugins/save", "id=weather&source=return+1").await;
    hub.admin("/schedules", &format!("time=07%3A05&action=restart&day=0&device={ID}")).await;
    hub.admin("/schedules", "time=22%3A00&action=home&day=1&device=5c013b000002").await;

    // Page, what it lists, what it leaves out. The menu names every display, so rows are told apart by their markup.
    for (path, yes, no) in [
        ("/?q=PING+kit", "id=\"card-5c013b000001\"", "id=\"card-5c013b000002\""),
        ("/?list=1&q=PING+kit", "<td><a href=\"/d/5c013b000001\"", "<td><a href=\"/d/5c013b000002\""),
        ("/plugins?q=desk+shows", "href=\"/plugins/weather\"", "href=\"/plugins/ping\""),
        ("/schedules?q=mon+07%3A05", ">07:05<", ">22:00<"),
        ("/activity?q=kitchen+updated", "Updated to 2.0.0", "Restarted: crash"),
        ("/activity?q=&bad=1", "Restarted: crash", "Updated to 2.0.0"),
        ("/activity?q=desk&bad=1", "No events match", "Restarted: crash"),
        (&format!("/d/{ID}?q=things"), "Shows &lt;things&gt;", "No plugins match"),
        ("/plugins?q=%3Cb%3Enone", "No plugins match &quot;&lt;b&gt;none&quot;", "href=\"/plugins/ping\""),
    ] {
        let page = hub.admin(path, "GET").await;
        assert!(page.contains(yes) && !page.contains(no), "{path}: {page}");
    }
    let refreshes = async |path: &str| hub.admin(path, "GET").await.contains("http-equiv=\"refresh\"");
    assert!(refreshes("/").await && refreshes("/activity").await);
    assert!(!refreshes("/?q=").await && !refreshes("/activity?q=").await, "would empty the field while typing");
    std::fs::remove_dir_all(&hub.app.dir).unwrap();
}

type Page = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>;

/// Opens the WebSocket of a page as a browser does.
async fn open(hub: &Hub, headers: &[(&'static str, &str)]) -> Result<Page, tokio_tungstenite::tungstenite::Error> {
    let mut req = format!("ws://{}/live", hub.addr).into_client_request().unwrap();
    for (k, v) in headers {
        req.headers_mut().insert(*k, v.parse().unwrap());
    }
    tokio_tungstenite::connect_async(req).await.map(|(ws, _)| ws)
}

/// The next message that `ok` accepts.
async fn next(ws: &mut Page, what: &str, ok: impl Fn(&Message) -> bool) -> Message {
    let found = async {
        loop {
            let m = ws.next().await.expect(what).expect(what);
            if ok(&m) {
                return m;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(8), found).await.unwrap_or_else(|_| panic!("timed out: {what}"))
}

async fn page(ws: &mut Page, with: &str) -> String {
    next(ws, with, |m| matches!(m, Message::Text(t) if t.contains(with))).await.into_text().unwrap().to_string()
}

#[tokio::test]
async fn an_open_page_stays_in_step_and_installs_plugins_and_firmware() {
    let hub = Hub::start().await;
    let state = Arc::new(Mutex::new(json!({"version": "1.4.0", "uptime": 5000, "active": "", "rssi": -60, "heap": 100000,
        "device": {"name": "Desk", "width": 320, "height": 240}, "plugins": []})));
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let has = |s: &str| seen.lock().unwrap().iter().any(|l| l.contains(s));
    let k = key(1);
    hub.app.change(|d| d.devices.insert(ID.into(), store::Device { key: public(&k), ..Default::default() })).unwrap();
    let connect = || {
        let (a, s, l) = (hub.addr.clone(), state.clone(), seen.clone());
        let keys = Keys { present: Some(k.clone()), sign: k.clone(), token: None };
        tokio::spawn(async move { display(&a, keys, s, l).await })
    };

    // Only for somebody logged in, and not for a page of another server that the browser sends the cookie to
    let (_, r) = hub.http("POST", "/login", "Content-Type: application/x-www-form-urlencoded\r\n", b"password=secret").await;
    let cookie = r.lines().find_map(|l| l.strip_prefix("set-cookie: ")).unwrap().split(';').next().unwrap();
    let origin = format!("http://{}", hub.addr);
    assert!(open(&hub, &[]).await.is_err());
    assert!(open(&hub, &[("Cookie", cookie), ("Origin", "http://127.0.0.1:1")]).await.is_err());
    let mut ws = open(&hub, &[("Cookie", cookie), ("Origin", &origin)]).await.unwrap();
    let show = |path: &str| Message::Text(json!({"view": path}).to_string().into());
    let screens = |v: Value| Message::Text(json!({"screens": v}).to_string().into());

    // The list notices a display that connects, without the message of an action
    ws.send(show("/?ok=Hello")).await.unwrap();
    assert!(!page(&mut ws, "Offline").await.contains("Hello"));
    let first = connect();
    page(&mut ws, "Online").await;

    // Its page gets the picture, and what changes on the display itself; a tap goes the other way
    let to = format!("/d/{ID}");
    ws.send(screens(json!({ID: false, "5c013b00000f": true}))).await.unwrap();
    let shot = |m: &Message| matches!(m, Message::Binary(b) if b.starts_with(ID.as_bytes()) && b.ends_with(b"picture"));
    next(&mut ws, "small picture", shot).await;
    assert!(hub.app.watched.lock().unwrap().is_empty(), "the overview does not hurry a display");
    ws.send(show(&to)).await.unwrap();
    ws.send(screens(json!({ID: true}))).await.unwrap();
    next(&mut ws, "picture", shot).await;
    assert_eq!(hub.app.watched.lock().unwrap().get(ID), Some(&1));
    state.lock().unwrap()["device"]["name"] = "Bench".into();
    page(&mut ws, "<title>Bench").await;
    ws.send(Message::Text(json!({"tap": ID, "x": 12, "y": 34}).to_string().into())).await.unwrap();
    until("tap", || has("POST /api/tap x=12&y=34")).await;

    // Plugins: from the library, uploaded, refused and dismissed
    hub.admin("/plugins/save", "id=ping&source=return+%7B+name+%3D+%22Pinger%22+%7D").await;
    page(&mut ws, "aria-label=\"Install Pinger\"").await;
    hub.admin(&format!("{to}/install"), "plugin=ping").await;
    until("plugin", || has("POST /api/plugin id=ping")).await;
    page(&mut ws, "from the library").await;
    let upload = async |path: &str, name: &str, content: &[u8]| {
        let mut form = format!("--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n\r\n").into_bytes();
        form.extend_from_slice(content);
        form.extend_from_slice(b"\r\n--B--\r\n");
        hub.http("POST", path, "Authorization: Bearer secret\r\nContent-Type: multipart/form-data; boundary=B\r\n", &form).await.1
    };
    assert!(upload(&format!("{to}/plugins"), "bad.lua", b"oops").await.contains("?ok="));
    page(&mut ws, "syntax error").await;
    hub.admin(&format!("{to}/uninstall"), "plugin=bad").await;
    until("dismissed", || has("DELETE /api/plugin id=bad")).await;
    assert!(!hub.admin(&to, "GET").await.contains("syntax error"));
    let (_, r) = hub
        .http(
            "POST",
            &format!("{to}/install"),
            "Authorization: Bearer secret\r\nContent-Type: application/x-www-form-urlencoded\r\n",
            b"plugin=none",
        )
        .await;
    assert!(r.contains("?err="));

    // Firmware: uploaded and installed in one step, with its progress on the page
    let bin = firmware;
    assert!(upload(&format!("{to}/firmware"), "f.bin", &bin("1.4.0")).await.contains("&err="), "it has that one");
    assert!(upload("/firmware", "f.bin", &bin("1.5.0")).await.contains("?ok="));
    page(&mut ws, "1.5.0 available").await;
    ws.send(show(&format!("{to}?tab=firmware"))).await.unwrap();
    assert!(upload(&format!("{to}/firmware"), "f.bin", &bin("1.10.0")).await.contains("&ok="));
    page(&mut ws, "Updating").await;
    until("restart", || hub.app.live(ID).is_none()).await;
    first.await.unwrap();
    state.lock().unwrap()["version"] = "1.10.0".into();
    connect();
    let done = page(&mut ws, "Done").await;
    assert!(!done.contains("available") && done.contains("1.5.0 (older)"));
    let sha = store::sha256(&bin("1.5.0"));
    hub.admin(&format!("{to}/update"), &format!("version={sha}")).await;
    until("the chosen version", || has(&format!("/device/firmware/{sha}"))).await;

    // Nobody looks any more, and the end of the login ends the connection
    ws.send(screens(json!({}))).await.unwrap();
    until("unwatched", || hub.app.watched.lock().unwrap().is_empty()).await;
    hub.http("POST", "/logout", &format!("Cookie: {cookie}\r\n"), b"").await;
    next(&mut ws, "close", |m| matches!(m, Message::Close(Some(c)) if u16::from(c.code) == 4401)).await;
    std::fs::remove_dir_all(&hub.app.dir).unwrap();
}

#[tokio::test]
async fn several_displays_at_once_and_firmware_from_the_release() {
    let sha = store::sha256(&firmware("2.0.0"));
    let hub = Hub::start_with(&github(&["2.0.0"]).await).await;

    let state = Arc::new(Mutex::new(json!({"version": "1.5.0", "uptime": 5000, "active": "", "device": {"name": "Desk"}, "plugins": []})));
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let has = |s: &str| seen.lock().unwrap().iter().any(|l| l.contains(s));
    let k = key(1);
    let stored = |k: &SigningKey, version: &str| store::Device { key: public(k), state: json!({"version": version}), ..Default::default() };
    hub.app
        .change(|d| {
            d.devices.insert(ID.into(), stored(&k, "1.5.0"));
            d.devices.insert("5c013b000002".into(), stored(&key(2), "2.0.0"));
        })
        .unwrap();
    let (a, s, l) = (hub.addr.clone(), state.clone(), seen.clone());
    tokio::spawn(async move { display(&a, Keys { present: Some(k.clone()), sign: k, token: None }, s, l).await });
    until("state", || hub.app.data.lock().unwrap().devices[ID].state["active"] == "").await;

    let both = format!("device={ID}&device=5c013b000002");
    let r = hub.admin("/together", &format!("action=brightness&brightness=20&{both}")).await;
    assert!(r.contains("Done%20on%201%20of%202%20displays"), "the other one is offline: {r}");
    assert!(has(r#"POST /api/device  {"brightness":51}"#));
    hub.admin("/together", &format!("action=home&{both}")).await;
    assert!(has("POST /api/run id="));
    hub.admin(&format!("/d/{ID}/brightness"), "brightness=99").await;
    assert!(has(r#"POST /api/device  {"brightness":99}"#));
    let refused = async |path: &str, form: &str| {
        let h = "Authorization: Bearer secret\r\nContent-Type: application/x-www-form-urlencoded\r\n";
        hub.http("POST", path, h, form.as_bytes()).await.1.contains("?err=")
    };
    assert!(refused("/together", "action=home").await && refused("/together", &format!("action=update&{both}")).await);

    // Only the one with the older version is updated
    assert!(hub.admin("/firmware/latest", "").await.contains("2%2E0%2E0"));
    hub.admin("/together", &format!("action=update&{both}")).await;
    assert_eq!(hub.app.rollout.lock().unwrap().as_ref().unwrap().items.len(), 1);
    until("pull", || has(&format!("/device/firmware/{sha}"))).await;
    std::fs::remove_dir_all(&hub.app.dir).unwrap();
}

#[tokio::test]
async fn one_step_from_the_release_to_the_display() {
    let sha = store::sha256(&firmware("1.4.0"));
    let hub = Hub::start_with(&github(&["1.2.0", "1.4.0", "1.10.0-beta", "1.3.9"]).await).await;
    let k = key(1);
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let state = Arc::new(Mutex::new(json!({"version": "1.5.0", "uptime": 5000, "device": {"name": "Desk"}, "plugins": []})));
    hub.app.change(|d| d.devices.insert(ID.into(), store::Device { key: public(&k), ..Default::default() })).unwrap();
    let (a, s, l) = (hub.addr.clone(), state.clone(), seen.clone());
    tokio::spawn(async move { display(&a, Keys { present: Some(k.clone()), sign: k, token: None }, s, l).await });
    let is = |v: &str| hub.app.data.lock().unwrap().devices[ID].state["version"] == v;
    until("state", || is("1.5.0")).await;
    let h = "Authorization: Bearer secret\r\n";
    let path = format!("/d/{ID}/latest");
    assert!(hub.http("POST", &path, h, b"").await.1.contains("&err="), "no way back by accident");
    state.lock().unwrap()["version"] = "1.3.0".into();
    fleet::refresh(&hub.app, ID, &hub.app.live(ID).unwrap()).await.unwrap();
    assert!(hub.http("POST", &path, h, b"").await.1.contains("&ok="));
    until("pull", || seen.lock().unwrap().iter().any(|l| l.contains(&sha))).await;
    std::fs::remove_dir_all(&hub.app.dir).unwrap();
}

#[tokio::test]
async fn any_released_version_can_be_chosen() {
    let hub = Hub::start_with(&github(&["1.9.0", "1.10.0", "2.0.0-beta", "6.6.6"]).await).await;
    let k = key(1);
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let state = Arc::new(Mutex::new(json!({"version": "1.9.5", "uptime": 5000, "device": {"name": "Desk"}, "plugins": []})));
    hub.app.change(|d| d.devices.insert(ID.into(), store::Device { key: public(&k), ..Default::default() })).unwrap();
    let (a, s, l) = (hub.addr.clone(), state.clone(), seen.clone());
    tokio::spawn(async move { display(&a, Keys { present: Some(k.clone()), sign: k, token: None }, s, l).await });
    until("state", || hub.app.data.lock().unwrap().devices[ID].state["version"] == "1.9.5").await;
    let refused = async |path: &str, form: &str| {
        let h = "Authorization: Bearer secret\r\nContent-Type: application/x-www-form-urlencoded\r\n";
        let (_, r) = hub.http("POST", path, h, form.as_bytes()).await;
        assert!(r.contains("err="), "{path} {form}: {r}");
        r
    };

    // Nobody has asked GitHub yet
    assert!(!hub.admin("/firmware", "GET").await.contains("1.10.0"));
    refused("/firmware/release", "tag=v1.9.0").await;
    let device = format!("/d/{ID}");
    hub.admin(&format!("{device}/releases"), "").await;

    // By number, with a mark for early ones, and without the one that has no firmware
    let page = hub.admin("/firmware", "GET").await;
    let at = |s: &str| page.find(s).unwrap_or_else(|| panic!("{s} is missing"));
    assert!(at("r-v2.0.0-beta") < at("Pre-release") && at("Pre-release") < at("r-v1.10.0") && at("r-v1.10.0") < at("r-v1.9.0"));
    assert!(page.contains("2026-12-28") && page.contains("https://github.com/x/1.9.0") && !page.contains("v0.1"));

    // A file is only kept if it is the released one
    let r = refused("/firmware/release", "tag=v6.6.6").await;
    assert!(r.contains("damaged") && hub.app.data.lock().unwrap().firmware.is_empty());
    hub.admin("/firmware/release", "tag=v1.10.0").await;
    hub.admin("/firmware/release", "tag=v1.10.0").await;
    let sha = store::sha256(&firmware("1.10.0"));
    assert!(hub.admin("/firmware", "GET").await.contains(&format!("#f-{sha}")));

    // The display offers all of them and suggests the newest finished one, here or not. An older one can be chosen.
    let page = hub.admin(&format!("{device}?tab=firmware"), "GET").await;
    assert!(page.contains("1.9.0 (older), on GitHub") && page.contains("2.0.0-beta, pre-release on GitHub"));
    assert!(page.contains("value=\"v6.6.6\" selected"));
    refused(&format!("{device}/update"), "version=v3").await;
    hub.admin(&format!("{device}/update"), "version=v1.9.0").await;
    let sha = store::sha256(&firmware("1.9.0"));
    until("pull", || seen.lock().unwrap().iter().any(|l| l.contains(&format!("/device/firmware/{sha}")))).await;

    // The list is still there after a restart
    assert_eq!(store::Data::load(&hub.app.dir).unwrap().releases.list.len(), 4);
    std::fs::remove_dir_all(&hub.app.dir).unwrap();
}

#[tokio::test]
async fn only_what_matters_is_asked_for_and_sent() {
    let hub = Hub::start().await;
    let k = key(1);
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let state = Arc::new(Mutex::new(
        json!({"version": "1.5.0", "uptime": 5000, "rssi": -50, "active": "", "device": {"name": "Desk"}, "plugins": []}),
    ));
    hub.app.change(|d| d.devices.insert(ID.into(), store::Device { key: public(&k), ..Default::default() })).unwrap();
    let (a, s, l) = (hub.addr.clone(), state.clone(), seen.clone());
    tokio::spawn(async move { display(&a, Keys { present: Some(k.clone()), sign: k, token: None }, s, l).await });
    let shown = |key: &str| hub.app.data.lock().unwrap().devices[ID].state[key].clone();
    until("state", || shown("version") == "1.5.0").await;
    sleep(Duration::from_millis(300)).await;

    // A measurement alone is no reason to renew every open page, anything else is
    let touched = || *hub.app.changed.borrow();
    let live = hub.app.live(ID).unwrap();
    let before = touched();
    state.lock().unwrap()["rssi"] = json!(-70);
    fleet::refresh(&hub.app, ID, &live).await.unwrap();
    assert!(touched() == before && shown("rssi") == -70);
    state.lock().unwrap()["active"] = json!("clock");
    fleet::refresh(&hub.app, ID, &live).await.unwrap();
    assert!(touched() > before);

    // Opening a page asks the displays at once, however long the hub had left them alone
    state.lock().unwrap()["active"] = json!("ping");
    let mut ws = open(&hub, &[("Authorization", "Bearer secret")]).await.unwrap();
    let text = |v: Value| Message::Text(v.to_string().into());
    ws.send(text(json!({"view": "/", "parts": true}))).await.unwrap();
    until("asked", || shown("active") == "ping").await;

    // First the whole page, packed, then only what changed
    let Message::Binary(b) = next(&mut ws, "page", |m| matches!(m, Message::Binary(_))).await else { unreachable!() };
    let mut z = flate2::write::GzDecoder::new(Vec::new());
    std::io::Write::write_all(&mut z, &b).unwrap();
    let page = String::from_utf8(z.finish().unwrap()).unwrap();
    assert!(page.contains("Desk") && b.len() * 2 < page.len());
    state.lock().unwrap()["device"]["name"] = json!("Kitchen");
    fleet::refresh(&hub.app, ID, &live).await.unwrap();
    let change = next(&mut ws, "change", |m| matches!(m, Message::Text(t) if t.contains("Kitchen"))).await.into_text().unwrap();
    assert!(change.starts_with("[[") && change.len() * 4 < page.len(), "{change}");

    // A page in the background gets nothing and does not count
    ws.send(text(json!({"view": "", "parts": true}))).await.unwrap();
    until("alone", || hub.app.looking.load(std::sync::atomic::Ordering::Relaxed) == 0).await;
    state.lock().unwrap()["device"]["name"] = json!("Hall");
    fleet::refresh(&hub.app, ID, &live).await.unwrap();
    assert!(tokio::time::timeout(Duration::from_millis(500), next(&mut ws, "none", |m| matches!(m, Message::Text(_)))).await.is_err());
    ws.send(text(json!({"view": "/", "parts": true}))).await.unwrap();
    next(&mut ws, "caught up", |m| matches!(m, Message::Text(t) if t.starts_with("[[") && t.contains("Hall"))).await;
    std::fs::remove_dir_all(&hub.app.dir).unwrap();
}

#[test]
fn a_plugin_folder_may_contain_unusable_files() {
    let dir = std::env::temp_dir().join(format!("cydm-hub-{}", store::hex(&rand::random::<[u8; 8]>())));
    assert!(store::plugin_files(&dir).unwrap().is_empty());
    std::fs::create_dir_all(dir.join("folder.lua")).unwrap();
    for (name, content) in
        [("mine.lua", &b"return {}"[..]), ("Not Mine.lua", b"x"), ("empty.lua", b""), ("binary.lua", b"\xff"), ("a.txt", b"x")]
    {
        std::fs::write(dir.join(name), content).unwrap();
    }
    let found = store::plugin_files(&dir).unwrap();
    assert_eq!(found.into_iter().collect::<Vec<_>>(), [("mine".to_owned(), "return {}".to_owned())]);
}
