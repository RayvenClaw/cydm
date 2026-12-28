// Copyright (C) 2026 RayvenClaw
// SPDX-License-Identifier: GPL-3.0-only
//! Everything the hub remembers: one JSON file plus the firmware images.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Serialize, Deserialize, Default)]
pub struct Data {
    pub devices: BTreeMap<String, Device>,
    pub plugins: BTreeMap<String, Plugin>,
    pub firmware: BTreeMap<String, Firmware>,
    /// Logins and until when they are valid, see web::session_key.
    #[serde(default)]
    pub sessions: BTreeMap<String, u64>,
    #[serde(default)]
    pub schedules: Vec<Schedule>,
    /// What happened to the displays, oldest first.
    #[serde(default)]
    pub events: VecDeque<Event>,
    /// Plugins that come with the hub. It restores them at every start.
    #[serde(skip)]
    pub bundled: BTreeSet<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Event {
    pub at: u64,
    pub device: String,
    pub bad: bool,
    pub text: String,
}

const MAX_EVENTS: usize = 500;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Action {
    /// A plugin ID; empty is the home screen.
    Show(String),
    Brightness(u8),
    Restart,
}

/// Runs at a time of day, in the time zone of each display.
#[derive(Serialize, Deserialize)]
pub struct Schedule {
    pub id: u64,
    pub minute: u16,
    /// Bit 0 is Monday.
    pub days: u8,
    pub devices: BTreeSet<String>,
    pub action: Action,
    pub created: u64,
    /// The last minute (since 1970) it was carried out for, per display.
    pub done: BTreeMap<String, u64>,
}

#[derive(Serialize, Deserialize)]
pub struct Rotation {
    pub plugins: Vec<String>,
    pub minutes: u64,
}

#[derive(Serialize, Deserialize, Default)]
pub struct Device {
    /// Public key, a compressed P-256 point in hex. Only the display has the private one.
    #[serde(default)]
    pub key: String,
    /// How firmware 1.1 logs in. Empty once the display has moved on to a key for good.
    #[serde(default)]
    pub token_hash: String,
    /// A name given here that the display does not know yet.
    #[serde(default)]
    pub rename: Option<String>,
    pub last_seen: u64,
    /// Last answer to /api/state, so an offline display still has a name and details.
    pub state: Value,
    /// Library plugins this display should have, with the revision of the shared settings it received.
    pub installed: BTreeMap<String, u64>,
    /// Plugins to delete as soon as the display is reachable.
    pub remove: BTreeSet<String>,
    #[serde(default)]
    pub rotation: Option<Rotation>,
    /// Since when it is offline, once that has been noted as an event.
    #[serde(default)]
    pub away: Option<u64>,
}

#[derive(Serialize, Deserialize, Default)]
pub struct Plugin {
    pub source: String,
    pub hash: String,
    /// Settings every display gets. Empty means each display keeps its own.
    pub settings: Map<String, Value>,
    pub settings_rev: u64,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Firmware {
    pub version: String,
    pub size: usize,
    pub added: u64,
}

impl Device {
    pub fn name<'a>(&'a self, id: &'a str) -> &'a str {
        self.rename.as_deref().or(self.state["device"]["name"].as_str()).unwrap_or(id)
    }
    pub fn plugin(&self, id: &str) -> Option<&Value> {
        self.state["plugins"].as_array()?.iter().find(|p| p["id"] == id)
    }
}

impl Data {
    pub fn load(dir: &Path) -> io::Result<Data> {
        match std::fs::read(dir.join("hub.json")) {
            Ok(b) => serde_json::from_slice(&b).map_err(io::Error::other),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Data::default()),
            Err(e) => Err(e),
        }
    }

    pub fn save(&self, dir: &Path) -> io::Result<()> {
        write_private(&dir.join("hub.json"), &serde_json::to_vec(self)?)
    }

    /// Name, version and settings of a library plugin. Only a display can run the Lua file
    /// to find out, so this comes from any display that has exactly this version.
    pub fn describe(&self, id: &str) -> Option<&Value> {
        let hash = &self.plugins.get(id)?.hash;
        self.devices.values().filter_map(|d| d.plugin(id)).find(|p| p["hash"] == hash.as_str())
    }

    pub fn plugin_name<'a>(&'a self, id: &'a str) -> &'a str {
        self.describe(id).and_then(|p| p["name"].as_str()).unwrap_or(id)
    }

    pub fn event(&mut self, device: &str, bad: bool, text: String) {
        self.events.push_back(Event { at: now(), device: device.to_owned(), bad, text });
        self.events.drain(..self.events.len().saturating_sub(MAX_EVENTS));
    }

    pub fn put_plugin(&mut self, id: &str, source: String) {
        let p = self.plugins.entry(id.to_owned()).or_default();
        p.hash = sha256(source.as_bytes());
        p.source = source;
    }

    /// Saves a plugin as a .lua file and in the library.
    pub fn save_plugin(&mut self, dir: &Path, id: &str, source: String) -> Result<(), String> {
        write_plugin(dir, id, &source).map_err(|e| format!("Could not save {id}.lua: {e}"))?;
        self.put_plugin(id, source);
        Ok(())
    }

    pub fn delete_plugin(&mut self, dir: &Path, id: &str) -> Result<(), String> {
        if self.plugins.contains_key(id) {
            match std::fs::remove_file(plugin_path(dir, id)) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(format!("Could not delete {id}.lua: {e}")),
                _ => _ = self.plugins.remove(id),
            }
        }
        Ok(())
    }

    /// Makes the library and its folder the same at a start. Bundled plugins are always as in the image; what else
    /// was there under their name is moved aside. Of the others the file wins, and one that has none, as from before
    /// there was a folder, gets it.
    pub fn sync_plugins(&mut self, bundled: BTreeMap<String, String>, dir: &Path) -> io::Result<()> {
        self.bundled = bundled.keys().cloned().collect();
        // Before anything that can fail, so a hub that cannot use the folder has them too.
        for (id, source) in &bundled {
            if !self.plugins.contains_key(id) {
                self.put_plugin(id, source.clone());
            }
        }
        let mut files = plugin_files(&dir.join("plugins"))?;
        for (id, source) in bundled {
            let path = plugin_path(dir, &id);
            if files.remove(&id).as_ref() != Some(&source) {
                let old = &self.plugins[&id].source;
                if path.symlink_metadata().is_ok() {
                    let to = moved_path(&path);
                    std::fs::rename(&path, &to)?;
                    println!("Moved another version of the bundled {id}.lua to {}", to.display());
                } else if *old != source {
                    write(&moved_path(&path), old.as_bytes(), 0o644)?;
                }
                write_plugin(dir, &id, &source)?;
            }
            self.put_plugin(&id, source);
        }
        for (id, source) in files {
            self.put_plugin(&id, source);
        }
        for (id, p) in &self.plugins {
            // Not over a file of the user's that was skipped.
            if plugin_path(dir, id).symlink_metadata().is_err() {
                write_plugin(dir, id, &p.source)?;
            }
        }
        Ok(())
    }

    pub fn install(&mut self, plugin: &str, device: &str, wanted: bool) {
        let Some(d) = self.devices.get_mut(device) else { return };
        if wanted {
            d.remove.remove(plugin);
            d.installed.entry(plugin.to_owned()).or_insert(0);
        } else if d.installed.remove(plugin).is_some() {
            d.remove.insert(plugin.to_owned());
        }
    }
}

/// The .lua files in a folder as ID and source. None if there is no such folder, as outside the image.
/// Files that cannot be plugins are skipped with a message.
pub fn plugin_files(dir: &Path) -> io::Result<BTreeMap<String, String>> {
    let entries = match std::fs::read_dir(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        r => r?,
    };
    let mut out = BTreeMap::new();
    for e in entries {
        let path = e?.path();
        if path.extension().is_none_or(|x| x != "lua") {
            continue;
        }
        let id = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| check_plugin(id, &s).map(|_| s)) {
            Ok(source) => _ = out.insert(id.to_owned(), source),
            Err(e) => println!("Skipped {}: {e}", path.display()),
        }
    }
    Ok(out)
}

fn plugin_path(dir: &Path, id: &str) -> PathBuf {
    dir.join("plugins").join(format!("{id}.lua"))
}

/// The first free one of x.lua.moved, x.lua.moved.2, x.lua.moved.3 and so on.
fn moved_path(path: &Path) -> PathBuf {
    let name = |n: u32| PathBuf::from(if n == 1 { format!("{}.moved", path.display()) } else { format!("{}.moved.{n}", path.display()) });
    (1..).map(name).find(|p| p.symlink_metadata().is_err()).unwrap()
}

fn write_plugin(dir: &Path, id: &str, source: &str) -> io::Result<()> {
    write(&plugin_path(dir, id), source.as_bytes(), 0o644)
}

/// Readable only by the hub: it holds tokens.
pub fn write_private(path: &Path, data: &[u8]) -> io::Result<()> {
    write(path, data, 0o600)
}

/// Written completely or not at all.
fn write(path: &Path, data: &[u8], mode: u32) -> io::Result<()> {
    let tmp: PathBuf = PathBuf::from(format!("{}.tmp", path.display()));
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(mode).open(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    std::fs::rename(tmp, path)
}

pub fn sha256(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The same rule as in the firmware, src/plugins.cpp.
pub fn valid_plugin_id(id: &str) -> bool {
    (1..=24).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'_')
}

pub fn check_plugin(id: &str, source: &str) -> Result<(), String> {
    if !valid_plugin_id(id) {
        return Err("File names may use a-z, 0-9, - and _, up to 24 characters".into());
    }
    if source.trim().is_empty() || source.len() > MAX_PLUGIN {
        return Err("A plugin needs 1 byte to 128 KB".into());
    }
    Ok(())
}

/// Largest plugin a display with an SD card takes, limit() in src/storage.cpp. Without one it is SMALL_PLUGIN.
pub const MAX_PLUGIN: usize = 128 * 1024;
/// Also the largest message a display accepts.
pub const SMALL_PLUGIN: usize = 32 * 1024;

/// The same rule as in the firmware, setName() in src/main.cpp. It counts bytes.
pub fn valid_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if (1..=40).contains(&name.len()) { Ok(name) } else { Err("The name needs 1 to 40 characters".into()) }
}

/// Size of one firmware slot, partitions.csv.
pub const MAX_FIRMWARE: usize = 0x1D_0000;

/// Checks that a file is CYD-M firmware for the ESP32 and returns its version.
pub fn firmware_version(bin: &[u8]) -> Result<String, &'static str> {
    if bin.len() < 24 || bin[0] != 0xE9 {
        return Err("This is not an ESP32 firmware file");
    }
    if bin[12..14] != [0, 0] {
        return Err("This firmware is for a different chip");
    }
    if bin.len() > MAX_FIRMWARE {
        return Err("This file is larger than a firmware slot");
    }
    const MARK: &[u8] = b"CYDM-FIRMWARE-VERSION=";
    let start =
        bin.windows(MARK.len()).position(|w| w == MARK).ok_or("This is not CYD-M firmware, or it is older than 1.1.0")? + MARK.len();
    let end = bin[start..].iter().take(40).position(|&b| b == b';').ok_or("The version in this file is damaged")?;
    let v = std::str::from_utf8(&bin[start..start + end]).unwrap_or("");
    if v.is_empty() || !v.bytes().all(|c| c.is_ascii_alphanumeric() || b".-+".contains(&c)) {
        return Err("The version in this file is damaged");
    }
    Ok(v.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_firmware() {
        let mut ok = vec![0u8; 64];
        ok[0] = 0xE9;
        ok.extend_from_slice(b"CYDM-FIRMWARE-VERSION=1.2.3;rest");
        assert_eq!(firmware_version(&ok).unwrap(), "1.2.3");
        let mut other_chip = ok.clone();
        other_chip[12] = 9;
        assert!(firmware_version(&other_chip).is_err());
        assert!(firmware_version(&ok[..64]).is_err());
        assert!(firmware_version(b"hello").is_err());
    }

    #[test]
    fn the_plugin_folder_and_the_library_are_the_same_after_a_start() {
        let dir = std::env::temp_dir().join(format!("cydm-hub-{}", hex(&rand::random::<[u8; 8]>())));
        std::fs::create_dir_all(dir.join("plugins")).unwrap();
        let image = |v: &str| BTreeMap::from(["same", "edited", "deleted"].map(|id| (id.to_owned(), v.to_owned())));
        let file = |id: &str| std::fs::read_to_string(plugin_path(&dir, id)).unwrap();
        let moved = |name: &str| std::fs::read_to_string(dir.join("plugins").join(name)).ok();
        let mut d = Data::default();
        d.put_plugin("old", "from hub.json".into());
        d.put_plugin("edited", "mine".into());
        assert!(d.sync_plugins(image("v1"), &dir.join("missing")).is_err());
        assert_eq!(
            (d.plugins["same"].source.as_str(), d.plugins["edited"].source.as_str()),
            ("v1", "mine"),
            "nothing is lost without a folder"
        );
        d.sync_plugins(image("v1"), &dir).unwrap();
        assert_eq!((file("old").as_str(), file("edited").as_str(), file("deleted").as_str()), ("from hub.json", "v1", "v1"));
        assert_eq!(moved("edited.lua.moved").as_deref(), Some("mine"), "from before there was a folder");

        d.save_plugin(&dir, "own", "mine".into()).unwrap();
        assert_eq!(file("own"), "mine");
        d.save_plugin(&dir, "gone", "x".into()).unwrap();
        d.delete_plugin(&dir, "gone").unwrap();
        d.save_plugin(&dir, "edited", "mine again".into()).unwrap();
        d.delete_plugin(&dir, "deleted").unwrap();
        assert!(!plugin_path(&dir, "gone").exists() && !plugin_path(&dir, "deleted").exists());
        std::fs::write(plugin_path(&dir, "own"), "changed by hand").unwrap();
        std::fs::write(plugin_path(&dir, "added"), "by hand").unwrap();
        std::fs::write(plugin_path(&dir, "old"), "").unwrap();

        d.sync_plugins(image("v2"), &dir).unwrap();
        for (id, source) in [("same", "v2"), ("edited", "v2"), ("deleted", "v2"), ("own", "changed by hand"), ("added", "by hand")] {
            assert_eq!((file(id).as_str(), d.plugins[id].source.as_str()), (source, source), "{id}");
        }
        assert_eq!((file("old").as_str(), d.plugins["old"].source.as_str()), ("", "from hub.json"), "unusable files are left alone");
        assert!(!d.plugins.contains_key("gone"));
        assert_eq!(moved("edited.lua.moved").as_deref(), Some("mine"), "an earlier one is kept");
        assert_eq!(moved("edited.lua.moved.2").as_deref(), Some("mine again"));
        let count = || std::fs::read_dir(dir.join("plugins")).unwrap().count();
        let files = count();
        d.sync_plugins(image("v2"), &dir).unwrap();
        assert_eq!(count(), files, "nothing to do");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unassigning_an_offline_display_is_remembered() {
        let mut d = Data::default();
        d.devices.insert("a".into(), Device::default());
        d.install("ping", "a", false);
        assert!(d.devices["a"].remove.is_empty(), "never delete what the hub did not install");
        d.install("ping", "a", true);
        d.install("ping", "a", false);
        assert!(d.devices["a"].remove.contains("ping"));
        d.install("ping", "a", true);
        assert!(d.devices["a"].remove.is_empty());
    }
}
