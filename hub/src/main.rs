// Copyright (C) 2026 RayvenClaw
// SPDX-License-Identifier: GPL-3.0-only
//! CYD-M Hub: one place to monitor, update and manage CYD-M displays.

mod clock;
mod fleet;
mod github;
mod live;
mod pack;
mod pages;
mod store;
#[cfg(test)]
mod tests;
mod web;

use std::collections::{BTreeMap, HashMap};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex};
use store::Data;

/// The tag of the release without its v, which the image build passes in. Other builds have the version in Cargo.toml.
pub const VERSION: &str = match option_env!("CYDM_HUB_VERSION") {
    Some(v) if !v.is_empty() => v,
    _ => env!("CARGO_PKG_VERSION"),
};

/// Lock order where several are needed: data, then live or history, then what belongs to one display. Never held across an await.
pub struct App {
    pub dir: PathBuf,
    pub data: Mutex<Data>,
    pub live: Mutex<HashMap<String, Arc<fleet::Live>>>,
    pub pending: Mutex<BTreeMap<String, fleet::Pending>>,
    pub rollout: Mutex<Option<fleet::Rollout>>,
    pub history: Mutex<HashMap<String, clock::History>>,
    pub password: String,
    /// Counts what the web interface may show differently now. Every open page waits for it.
    pub changed: tokio::sync::watch::Sender<u64>,
    /// How many open pages show a display. While one does, the hub asks that display more often.
    pub watched: Mutex<HashMap<String, usize>>,
    /// How many pages are open and in view. While there are none, the hub asks the displays less often.
    pub looking: AtomicUsize,
    /// Where the list of released versions is.
    pub releases: String,
    /// How long a display must stay on its old version before an update counts as failed.
    pub settle: std::time::Duration,
    /// Held while a wrong password is being punished, so guesses cannot run in parallel.
    pub login: tokio::sync::Mutex<()>,
}

impl App {
    pub fn new(dir: PathBuf, password: String) -> io::Result<Arc<App>> {
        std::fs::create_dir_all(dir.join("firmware"))?;
        std::fs::create_dir_all(dir.join("plugins"))?;
        let data = Mutex::new(Data::load(&dir)?);
        Ok(Arc::new(App {
            dir,
            data,
            live: Mutex::default(),
            pending: Mutex::default(),
            rollout: Mutex::default(),
            history: Mutex::default(),
            password,
            changed: tokio::sync::watch::Sender::new(0),
            watched: Mutex::default(),
            looking: AtomicUsize::new(0),
            releases: github::RELEASES.into(),
            settle: std::time::Duration::from_secs(15),
            login: tokio::sync::Mutex::default(),
        }))
    }

    pub fn live(&self, id: &str) -> Option<Arc<fleet::Live>> {
        self.live.lock().unwrap().get(id).cloned()
    }

    /// Changes the stored data and writes it to disk.
    pub fn change<T>(&self, f: impl FnOnce(&mut Data) -> T) -> Result<T, String> {
        let mut data = self.data.lock().unwrap();
        let out = f(&mut data);
        let saved = data.save(&self.dir).map_err(|e| format!("Could not save: {e}"));
        drop(data);
        self.touch(); // also without saving: what changed is in effect
        saved.map(|_| out)
    }

    /// Whether somebody works with this display.
    pub fn watched(&self, id: &str) -> bool {
        self.watched.lock().unwrap().contains_key(id)
    }

    /// Brings every open page up to date.
    pub fn touch(&self) {
        self.changed.send_modify(|n| *n += 1);
    }

    /// Lets every connected display compare itself with the library now instead of at the next poll.
    pub fn wake_all(&self) {
        for l in self.live.lock().unwrap().values() {
            l.wake.notify_one();
        }
    }
}

fn password(dir: &Path) -> io::Result<String> {
    if let Some(p) = std::env::var("HUB_PASSWORD").ok().filter(|p| !p.is_empty()) {
        return Ok(p);
    }
    let file = dir.join("password");
    if let Ok(p) = std::fs::read_to_string(&file) {
        return Ok(p.trim().to_owned());
    }
    let p = store::hex(&rand::random::<[u8; 10]>());
    store::write_private(&file, p.as_bytes())?;
    println!("Generated the password: {p}");
    Ok(p)
}

/// The image has no shell or curl, so the binary checks itself.
fn healthcheck(port: u16) -> io::Result<()> {
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port))?;
    s.set_read_timeout(Some(std::time::Duration::from_secs(3)))?;
    s.write_all(b"GET /health HTTP/1.0\r\n\r\n")?;
    let mut b = [0; 12];
    s.read_exact(&mut b)?;
    if b.ends_with(b"200") { Ok(()) } else { Err(io::Error::other("unhealthy")) }
}

#[tokio::main]
async fn main() -> io::Result<()> {
    let port = std::env::var("HUB_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8080);
    if std::env::args().nth(1).as_deref() == Some("healthcheck") {
        return healthcheck(port);
    }
    let dir = PathBuf::from(std::env::var("HUB_DATA").unwrap_or("/data".into()));
    std::fs::create_dir_all(&dir)?;
    let app = App::new(dir.clone(), password(&dir)?)?;
    let bundled = store::plugin_files(Path::new("/plugins"))?;
    // Without a writable folder the library still works, it just cannot be changed.
    if let Err(e) = app.change(|d| d.sync_plugins(bundled, &dir)).map_err(io::Error::other)? {
        println!("Cannot use {}: {e}. It has to be writable by uid 10001: sudo chown 10001 FOLDER", dir.join("plugins").display());
    }
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await?;
    println!("CYD-M Hub {VERSION} on port {port}");
    // As PID 1 in a container nothing handles SIGTERM for us. Everything is on disk already, so just stop.
    tokio::spawn(clock::run(app.clone()));
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        r = web::serve(listener, app) => r,
        _ = term.recv() => Ok(()),
        _ = tokio::signal::ctrl_c() => Ok(()),
    }
}
