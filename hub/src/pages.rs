// Copyright (C) 2026 RayvenClaw
// SPDX-License-Identifier: GPL-3.0-only
//! The web interface, rendered on the server. It works without JavaScript.

use crate::App;
use crate::clock::{History, SAMPLE};
use crate::fleet::{BAD_RESTARTS, Progress};
use crate::store::{Action, Data, Device, Event, now, sha256};
use axum::response::Html;
use maud::{DOCTYPE, Html as Markup, html};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::LazyLock;

type Query = HashMap<String, String>;

/// Line icons on a 24 px grid, the same drawings as in whitepaper (github.com/RayvenClaw/whitepaper, GPL-3.0-only).
fn icon(name: &str) -> Markup {
    let path = match name {
        "displays" => "M4 5h16v11H4zM9 20h6M12 16v4",
        "plugins" => "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z",
        "firmware" => "M12 16V4M7 9l5-5 5 5M4 16v4h16v-4",
        "schedules" => "M12 4a8 8 0 100 16 8 8 0 000-16zM12 8v4l3 2",
        "activity" => "M4 12h4l3-7 3 14 2-7h4",
        "search" => "M11 4a7 7 0 100 14 7 7 0 000-14zM16 16l5 5",
        "edit" => "M5 19l1-4L16.5 4.5l3 3L9 18z",
        _ => "M10 4H5v16h5M14 8l4 4-4 4M18 12H9",
    };
    html! { svg.icon viewBox="0 0 24 24" aria-hidden="true" { path d=(path); } }
}

fn logo() -> Markup {
    html! { span.logo {
        svg viewBox="0 0 32 32" aria-hidden="true" { rect width="32" height="32" rx="9" {} path d="M7.5 9h17v11h-17zM12.5 24h7M16 20v4" {} }
        span { "CYD-M Hub" }
    } }
}

pub const STYLE: &str = include_str!("style.css");
static STYLE_ID: LazyLock<String> = LazyLock::new(|| sha256(STYLE.as_bytes())[..8].to_owned());

fn head(title: &str, refresh: Option<u32>) -> Markup {
    html! { head {
        meta charset="utf-8";
        meta name="viewport" content="width=device-width,initial-scale=1";
        @if let Some(s) = refresh { meta http-equiv="refresh" content=(s); }
        title { (title) " - CYD-M Hub" }
        link rel="icon" href="/favicon.svg";
        link rel="stylesheet" href={ "/style.css?" (*STYLE_ID) };
    } }
}

/// The frame around every page. `here` is the path of the menu entry to highlight.
fn page(app: &App, data: &Data, title: &str, here: &str, refresh: Option<u32>, q: &Query, body: Markup) -> Html<String> {
    let link = |to: &str, name: &str, text: &str, count: usize, waiting: bool| {
        html! {
            a.active[to == here] href=(to) aria-current=[(to == here).then_some("page")] {
                (icon(name)) span.name { (text) } @if count > 0 { span.count.wait[waiting] { (count) @if waiting { " new" } } }
            }
        }
    };
    let waiting = app.pending.lock().unwrap().len();
    let live = app.live.lock().unwrap();
    Html(
        html! {
            (DOCTYPE)
            html lang="en" {
                (head(title, refresh))
                body {
                    div.shell {
                        aside {
                            a.brand href="/" { (logo()) }
                            nav.group {
                                (link("/", "displays", "Displays", if waiting > 0 { waiting } else { data.devices.len() }, waiting > 0))
                                (link("/plugins", "plugins", "Plugins", data.plugins.len(), false))
                                (link("/schedules", "schedules", "Schedules", data.schedules.len(), false))
                                (link("/activity", "activity", "Activity", 0, false))
                                (link("/firmware", "firmware", "Firmware", 0, false))
                            }
                            @if !data.devices.is_empty() {
                                nav.group.each aria-label="Each display" {
                                    small { "Your displays" }
                                    @for (id, d) in by_name(data) {
                                        @let to = format!("/d/{id}");
                                        a.active[to == here] href=(to) aria-current=[(to == here).then_some("page")] {
                                            i.dot.on[live.contains_key(id)] {} span.name { (d.name(id)) }
                                            @if !live.contains_key(id) { span.sr { "offline" } }
                                        }
                                    }
                                }
                            }
                            div.foot {
                                span.muted { "Version " (crate::VERSION) }
                                form method="post" action="/logout" { button.quiet title="Log out" { (icon("out")) span { "Log out" } } }
                            }
                        }
                        main {
                            @if let Some(t) = q.get("ok") { p.toast role="status" { (t) } }
                            @if let Some(t) = q.get("err") { p.toast.err role="alert" { (t) } }
                            (body)
                            footer.muted {
                                "Copyright (C) 2026 RayvenClaw. Free software under the "
                                a href="https://www.gnu.org/licenses/gpl-3.0.html" { "GNU GPL, version 3" }
                                ", without any warranty. "
                                a href="https://github.com/RayvenClaw/cydm" { "Source and licenses" }
                            }
                        }
                    }
                }
            }
        }
        .into_string(),
    )
}

/// By name, because the IDs are hardware addresses that mean nothing to a person.
fn by_name(data: &Data) -> Vec<(&String, &Device)> {
    let mut all: Vec<_> = data.devices.iter().collect();
    all.sort_by_key(|(id, d)| d.name(id).to_lowercase());
    all
}

/// A bare document for the frames that refresh themselves, so forms around them are left alone.
fn frame(refresh: u32, body: Markup) -> Html<String> {
    Html(
        html! {
            (DOCTYPE)
            html lang="en" {
                (head("Display", Some(refresh)))
                body.frame { (body) }
            }
        }
        .into_string(),
    )
}

pub fn login(error: Option<&str>) -> Html<String> {
    Html(
        html! {
            (DOCTYPE)
            html lang="en" {
                (head("Log in", None))
                body.login {
                    form method="post" action="/login" {
                        h1 { (logo()) }
                        label { "Password" input type="password" name="password" required autofocus autocomplete="current-password"; }
                        @if let Some(e) = error { p.error role="alert" { (e) } }
                        button.primary { "Log in" }
                    }
                }
            }
        }
        .into_string(),
    )
}

fn ago(t: u64) -> String {
    match now().saturating_sub(t) {
        _ if t == 0 => "never".into(),
        s @ 0..60 => format!("{s} s ago"),
        s @ 60..3600 => format!("{} min ago", s / 60),
        s @ 3600..86400 => format!("{} h ago", s / 3600),
        s => format!("{} days ago", s / 86400),
    }
}

pub fn duration(s: u64) -> String {
    match s {
        0..3600 => format!("{} min", s / 60),
        3600..86400 => format!("{} h {} min", s / 3600, s % 3600 / 60),
        _ => format!("{} days {} h", s / 86400, s % 86400 / 3600),
    }
}

fn status(online: bool, d: &Device) -> Markup {
    html! { @if online { span.st.success { "Online" } } @else { span.st { "Offline" } " " span.muted { "seen " (ago(d.last_seen)) } } }
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// What a display is showing, with its name instead of its ID.
fn showing(d: &Device) -> String {
    match text(&d.state["active"]) {
        "" => "Home screen".into(),
        id => d.plugin(id).map_or(id, |p| text(&p["name"])).to_owned(),
    }
}

fn plugin_errors(app: &App, id: &str) -> HashMap<String, String> {
    app.live(id).map(|l| l.errors.lock().unwrap().iter().map(|(k, (_, e))| (k.clone(), e.clone())).collect()).unwrap_or_default()
}

// ---- search

fn wanted(q: &Query) -> &str {
    q.get("q").map_or("", |s| s.trim())
}

/// Every word has to appear somewhere, in any order.
fn matches(wanted: &str, texts: &[&str]) -> bool {
    let all = texts.join("\n").to_lowercase();
    wanted.to_lowercase().split_whitespace().all(|w| all.contains(w))
}

/// `to` is the page itself. One that refreshes would empty the field while somebody types, so there it is only a link to
/// the same page with a query, which stands still.
fn search(q: &Query, to: &str, what: &str, hint: &str, refreshes: bool, more: Markup) -> Markup {
    let label = format!("Search {what}");
    html! {
        @if refreshes && !q.contains_key("q") { a.button.search href={ (to) "?q=" } { (icon("search")) (label) } }
        @else {
            form.search role="search" action=(to) {
                input type="search" name="q" value=(wanted(q)) placeholder=(hint) aria-label=(label) maxlength="100" autocomplete="off" autofocus[refreshes && wanted(q).is_empty()];
                (more)
                button { (icon("search")) "Search" }
                @if q.contains_key("q") { a.button href=(to) { "Clear" } }
            }
        }
    }
}

fn filtered(q: &Query) -> bool {
    !wanted(q).is_empty() || q.contains_key("bad")
}

fn found(q: &Query, n: usize, of: usize, what: &str) -> Markup {
    html! { @if filtered(q) {
        @if n == 0 { p.empty role="status" { "No " (what) " match" @if !wanted(q).is_empty() { " \"" (wanted(q)) "\"" } "." } }
        @else { p.muted role="status" { (n) " of " (of) " " (what) } }
    } }
}

// ---- displays

pub fn fleet(app: &App, q: &Query) -> Html<String> {
    let data = app.data.lock().unwrap();
    // A refresh would repeat the message of the last action for ever, or empty a name being typed.
    let refresh =
        (!q.contains_key("q") && !q.contains_key("ok") && !q.contains_key("err") && app.pending.lock().unwrap().is_empty()).then_some(10);
    let list: Vec<_> = by_name(&data)
        .into_iter()
        .filter(|(id, d)| {
            let s = &d.state;
            let mut texts = vec![d.name(id), id, text(&s["version"]), text(&s["ip"]), text(&s["ssid"]), text(&s["restart"])];
            texts.push(if app.live(id).is_some() { "online" } else { "offline" });
            for p in s["plugins"].as_array().into_iter().flatten() {
                texts.extend([text(&p["id"]), text(&p["name"]), if text(&p["error"]).is_empty() { "" } else { "plugin error" }]);
            }
            matches(wanted(q), &texts)
        })
        .collect();
    let body = html! {
        div.head {
            h1 { "Displays" }
            @if !data.devices.is_empty() { (search(q, "/", "displays", "Name, address, plugin, offline", true, html! {})) }
        }
        (waiting(app))
        @if data.devices.is_empty() {
            p.empty { "No displays yet. On a display, open Settings, choose \"Set hub address\" and enter the address of this page. It then appears here for approval." }
        } @else { (found(q, list.len(), data.devices.len(), "displays")) }
        @if !list.is_empty() {
            div.table { table {
                thead { tr { th { "Name" } th { "Status" } th { "Showing" } th { "Version" } th { "Wi-Fi" } th { "Free memory" } th { "Running for" } } }
                tbody {
                    @for (id, d) in list {
                        @let on = app.live(id).is_some();
                        @let s = &d.state;
                        tr {
                            td { a href={ "/d/" (id) } { (d.name(id)) } }
                            td { (status(on, d)) @if on && BAD_RESTARTS.contains(&text(&s["restart"])) { " " span.st.failure { "restarted after a " (if s["restart"] == "crash" { "crash" } else { "hang" }) } } }
                            td { (showing(d)) @if d.state["plugins"].as_array().is_some_and(|p| p.iter().any(|p| !text(&p["error"]).is_empty())) { " " span.st.failure { "plugin error" } } }
                            td { (text(&s["version"])) }
                            @if on {
                                td { (s["rssi"]) " dBm" }
                                td { (s["heap"].as_u64().unwrap_or(0) / 1024) " KB" }
                                td { (duration(s["uptime"].as_u64().unwrap_or(0))) }
                            } @else { td { "-" } td { "-" } td { "-" } }
                        }
                    }
                }
            } }
        }
    };
    page(app, &data, "Displays", "/", refresh, q, body)
}

fn waiting(app: &App) -> Markup {
    let pending = app.pending.lock().unwrap();
    html! { @if !pending.is_empty() {
        section.card.wait {
            h2 { "Waiting for approval" }
            p.muted { "Approve a display only if this code is the one under Settings on its screen. It can then be fully controlled from here." }
            ul.lines {
                @for (id, p) in pending.iter() {
                    li {
                        span { b.code { (p.code) } small { "ID " (id) ", from " (p.ip) } }
                        form.row method="post" action={ "/approve/" (id) } {
                            input type="hidden" name="code" value=(p.code);
                            label { "Name" input name="name" value=(p.name) maxlength="40" required; }
                            button.primary { "Approve" }
                        }
                        @if p.replaces { p.error { "A display with this ID is already known, but it has a different key. Approve this one only if you erased that display." } }
                    }
                }
            }
        }
    } }
}

pub fn device(app: &App, id: &str, q: &Query) -> Html<String> {
    let on = app.live(id).is_some();
    let errors = plugin_errors(app, id);
    let data = app.data.lock().unwrap();
    let Some(d) = data.devices.get(id) else { return missing(app, &data, "display") };
    let s = &d.state;
    let dev = &s["device"];
    let (w, h) = (dev["width"].as_u64().unwrap_or(320), dev["height"].as_u64().unwrap_or(240));
    let act = |path: &str| format!("/d/{id}/{path}");
    let all: Vec<&Value> = s["plugins"].as_array().into_iter().flatten().collect();
    let list: Vec<&Value> = all
        .iter()
        .copied()
        .filter(|p| {
            let failed = errors.contains_key(text(&p["id"])) || !text(&p["error"]).is_empty();
            matches(wanted(q), &[text(&p["id"]), text(&p["name"]), text(&p["description"]), if failed { "error" } else { "" }])
        })
        .collect();
    page(
        app,
        &data,
        d.name(id),
        &format!("/d/{id}"),
        None,
        q,
        html! {
            div.head {
                div.actions { h1 { (d.name(id)) } (status(on, d)) }
                details.rename {
                    summary.button { (icon("edit")) "Rename" }
                    form.row method="post" action=(act("name")) {
                        label { "Name" input name="name" value=(d.name(id)) maxlength="40" required; }
                        button.primary { "Save name" }
                    }
                }
            }
            div.detail {
                div {
                    @if on {
                        div.board { iframe src=(act("live")) width=(w) height=(h) title="Current contents of the display. Click to tap." {} }
                        div.actions {
                            form method="post" action=(act("run")) { button name="plugin" value="" { "Home screen" } }
                            form method="post" action=(act("restart")) { button { "Restart" } }
                        }
                    }
                    dl.card {
                        dt { "Version" } dd { (text(&s["version"])) }
                        dt { "Address" } dd { @let ip = text(&s["ip"]); a href={ "http://" (ip) } { (ip) } }
                        dt { "Wi-Fi" } dd { (text(&s["ssid"])) ", " (s["rssi"]) " dBm" }
                        dt { "Free memory" } dd { (s["heap"].as_u64().unwrap_or(0) / 1024) " KB, lowest " (s["min_heap"].as_u64().unwrap_or(0) / 1024) " KB" }
                        @if let Some(mb) = s["storage"]["card_mb"].as_u64() {
                            dt { "Plugins on" } dd { @if mb == 0 { "Internal memory" } @else { (format!("SD card, {:.1} GB", mb as f64 / 1024.0)) } }
                        }
                        dt { "Running for" } dd { (duration(s["uptime"].as_u64().unwrap_or(0))) }
                        @if !s["restart"].is_null() { dt { "Last restart" } dd { (text(&s["restart"])) } }
                        dt { "Panel" } dd { (w) "x" (h) ", " (text(&dev["panel"])) }
                        dt { "ID" } dd { (id) }
                    }
                    @if let Some(h) = app.history.lock().unwrap().get(id).filter(|h| h.len() > 1) {
                        section { h2 { "Last 24 hours" } (chart(h, "Wi-Fi signal", "dBm", |s| s.1)) (chart(h, "Free memory", "KB", |s| s.2)) }
                    }
                    @if on { h2 { "Log" } iframe.log src=(act("log")) title="Log" {} }
                }
                div {
                    section #plugins {
                        h2 { "Plugins" }
                        // A handful is seen at a glance.
                        @if all.len() > 5 || q.contains_key("q") { (search(q, &format!("/d/{id}#plugins"), "plugins", "Name or description", false, html! {})) }
                        (found(q, list.len(), all.len(), "plugins"))
                        @if !list.is_empty() || wanted(q).is_empty() { ul.lines.card {
                            @for p in list {
                                @let pid = text(&p["id"]);
                                @let managed = d.installed.contains_key(pid);
                                li {
                                    div {
                                        b { (text(&p["name"])) } " " span.muted { (text(&p["version"])) @if managed { ", from the library" } @if s["active"] == pid { ", on screen" } }
                                        p.muted { (text(&p["description"])) }
                                        @if !text(&p["error"]).is_empty() { p.error { (text(&p["error"])) } }
                                        @if let Some(e) = errors.get(pid) { p.error { "The library version was refused: " (e) } }
                                    }
                                    @if on {
                                        div.actions {
                                            form method="post" action=(act("run")) { button.primary name="plugin" value=(pid) { "Show" } }
                                            @if p["settings"].as_array().is_some_and(|s| !s.is_empty()) { a.button href=(act(&format!("plugin/{pid}"))) { "Settings" } }
                                            @if managed { a.button href={ "/plugins/" (pid) } { "Library" } }
                                            @else { form method="post" action=(act(&format!("plugin/{pid}/library"))) { button { "Copy to library" } } }
                                            (confirm("Delete", "Delete it and its settings from this display", &act(&format!("plugin/{pid}/delete"))))
                                        }
                                    }
                                }
                            }
                            @for (pid, e) in errors.iter().filter(|(p, _)| d.plugin(p).is_none()) {
                                li { div { b { (pid) } p.error { "Could not be installed: " (e) } } }
                            }
                        } }
                        p { a href="/plugins" { "Add plugins from the library" } }
                    }
                    @if on {
                        section {
                            h2 { "Display settings" }
                            form.card method="post" action=(act("device")) {
                                label { "Brightness" input type="range" name="brightness" min="5" max="255" value=(dev["brightness"]); }
                                label { "Dim after minutes without a touch (0 = never)" input type="number" name="dim" min="0" max="1440" value=(dev["dim"]); }
                                @if let Some(auto) = dev["autostart"].as_str() {
                                    label { "Start with" select name="autostart" {
                                        option value="" { "What was on screen last" }
                                        @for p in s["plugins"].as_array().into_iter().flatten() {
                                            option value=(text(&p["id"])) selected[p["id"] == auto] { (text(&p["name"])) }
                                        }
                                        // Perhaps on an SD card that is not in.
                                        @if !auto.is_empty() && d.plugin(auto).is_none() { option value=(auto) selected { (auto) " (missing)" } }
                                    } }
                                }
                                label.inline { input type="checkbox" name="flip" value="1" checked[dev["flip"] == true]; "Rotate by 180 degrees" }
                                label.inline { input type="checkbox" name="invert" value="1" checked[dev["invert"] == true]; "Invert colours" }
                                label { "Time zone (POSIX format)" input name="tz" value=(text(&dev["tz"])) maxlength="60"; }
                                button.primary { "Save display settings" }
                            }
                        }
                    }
                    (rotation(d, &act("rotation")))
                    section {
                        h2 { "Activity" }
                        (events(&data, data.events.iter().rev().filter(|e| e.device == id).take(8), false))
                    }
                    section {
                        h2 { "Remove" }
                        p { "The hub forgets this display. Its plugins and settings stay on it." }
                        (confirm("Remove display", "Yes, remove it", &act("forget")))
                    }
                }
            }
        },
    )
}

fn rotation(d: &Device, action: &str) -> Markup {
    let all: Vec<&Value> = d.state["plugins"].as_array().into_iter().flatten().collect();
    let r = d.rotation.as_ref();
    html! { @if all.len() > 1 || r.is_some() {
        section {
            h2 { "Rotation" }
            form.card method="post" action=(action) {
                p.muted { "Shows the chosen plugins in turn. It waits while something else is on screen. Choose none to turn it off." }
                @for p in all {
                    label.inline { input type="checkbox" name="plugin" value=(text(&p["id"])) checked[r.is_some_and(|r| r.plugins.iter().any(|x| p["id"] == x.as_str()))]; (text(&p["name"])) }
                }
                label { "Minutes for each" input type="number" name="minutes" min="1" max="1440" value=(r.map_or(5, |r| r.minutes)) required; }
                button.primary { "Save rotation" }
            }
        }
    } }
}

/// One line over the last day, with a gap where the display was offline. The browser shows each title while pointing at it.
fn chart(h: &History, name: &str, unit: &str, value: fn(&(u64, i64, i64)) -> i64) -> Markup {
    const W: f64 = 360.0;
    const H: f64 = 70.0;
    let (low, high) = h.iter().map(value).fold((i64::MAX, i64::MIN), |(a, b), v| (a.min(v), b.max(v)));
    // A quiet line stays quiet instead of having its noise blown up to the full height.
    let (bottom, top) = if high - low < 10 { (low - 5, high + 5) } else { (low, high) };
    let start = now().saturating_sub(86400);
    let x = |t: u64| t.saturating_sub(start) as f64 / 86400.0 * W;
    let y = |v: i64| 4.0 + (top - v) as f64 / (top - bottom) as f64 * (H - 8.0);
    let mut path = String::new();
    let mut before = 0;
    for s in h {
        let joined = before != 0 && s.0 - before < SAMPLE * 2;
        path += &format!("{}{:.1} {:.1}", if joined { "L" } else { "M" }, x(s.0), y(value(s)));
        before = s.0;
    }
    let last = h.back().map_or(0, value);
    html! {
        figure.card.chart {
            figcaption { b { (name) } span.muted { "now " (last) " " (unit) ", lowest " (low) ", highest " (high) } }
            svg viewBox={ "0 0 " (W) " " (H) } role="img" aria-label={ (name) " over the last 24 hours, lowest " (low) ", highest " (high) " " (unit) } {
                @for g in 0..=4 { path.grid d={ "M" (g as f64 * W / 4.0) " 0v" (H) } {} }
                path.line d=(path) {}
                @for s in h { rect.hit x=(format!("{:.1}", x(s.0) - 1.0)) y="0" width="2.5" height=(H) { title { (value(s)) " " (unit) ", " (ago(s.0)) } } }
            }
            div.axis.muted { span { "24 h ago" } span { "12 h ago" } span { "now" } }
        }
    }
}

fn events<'a>(data: &Data, list: impl Iterator<Item = &'a Event>, named: bool) -> Markup {
    let mut list = list.peekable();
    html! {
        @if list.peek().is_none() { p.empty { "Nothing yet. Restarts, updates, errors and lost connections appear here." } }
        @else {
            ul.lines.card.events {
                @for e in list {
                    li {
                        div {
                            @if named { @if let Some(d) = data.devices.get(&e.device) { a href={ "/d/" (e.device) } { (d.name(&e.device)) } " " } @else { (e.device) " " } }
                            span.error[e.bad] { (e.text) }
                        }
                        span.muted { (ago(e.at)) }
                    }
                }
            }
        }
    }
}

pub fn activity(app: &App, q: &Query) -> Html<String> {
    let data = app.data.lock().unwrap();
    let bad = q.contains_key("bad");
    let list: Vec<&Event> = data
        .events
        .iter()
        .rev()
        .filter(|e| {
            (e.bad || !bad) && matches(wanted(q), &[&e.text, &e.device, data.devices.get(&e.device).map_or("", |d| d.name(&e.device))])
        })
        .collect();
    let only = html! { label.inline { input type="checkbox" name="bad" value="1" checked[bad]; "Problems only" } };
    let body = html! {
        div.head { h1 { "Activity" } (search(q, "/activity", "activity", "Display or event", true, only)) }
        (found(q, list.len(), data.events.len(), "events"))
        @if !list.is_empty() || !filtered(q) { (events(&data, list.into_iter().take(if filtered(q) { usize::MAX } else { 200 }), true)) }
    };
    page(app, &data, "Activity", "/activity", (!q.contains_key("q")).then_some(30), q, body)
}

const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

pub fn schedules(app: &App, q: &Query) -> Html<String> {
    let data = app.data.lock().unwrap();
    // Every plugin some display has, by ID, with its name.
    let plugins: std::collections::BTreeMap<&str, &str> =
        data.devices.values().filter_map(|d| d.state["plugins"].as_array()).flatten().map(|p| (text(&p["id"]), text(&p["name"]))).collect();
    let what = |a: &Action| match a {
        Action::Show(p) if p.is_empty() => "Show the home screen".to_owned(),
        Action::Show(p) => format!("Show {}", plugins.get(p.as_str()).unwrap_or(&p.as_str())),
        Action::Brightness(b) => format!("Brightness {} %", (*b as u32 * 100).div_ceil(255)),
        Action::Restart => "Restart".into(),
    };
    let mut list: Vec<_> = data
        .schedules
        .iter()
        .map(|s| {
            let days = DAYS.iter().enumerate().filter(|(i, _)| s.days >> i & 1 == 1).map(|(_, d)| *d).collect::<Vec<_>>().join(", ");
            let on = s.devices.iter().filter_map(|id| data.devices.get(id).map(|d| d.name(id))).collect::<Vec<_>>().join(", ");
            let time = format!("{:02}:{:02} {}", s.minute / 60, s.minute % 60, what(&s.action));
            (s, time, format!("{}: {on}", if s.days == 127 { "Every day" } else { &days }))
        })
        .filter(|(_, time, on)| matches(wanted(q), &[time, on]))
        .collect();
    list.sort_by_key(|(s, ..)| s.minute);
    page(
        app,
        &data,
        "Schedules",
        "/schedules",
        None,
        q,
        html! {
            div.head {
                h1 { "Schedules" }
                @if !data.schedules.is_empty() { (search(q, "/schedules", "schedules", "Time, action, day, display", false, html! {})) }
            }
            p { "Times are in the time zone set on each display. One that is offline catches up if it returns within ten minutes." }
            (found(q, list.len(), data.schedules.len(), "schedules"))
            @if data.schedules.is_empty() { p.empty { "No schedules yet. For example: dim every display at 22:00, or show a dashboard in the morning." } }
            @else if !list.is_empty() {
                ul.lines.card {
                    @for (s, time, on) in list {
                        li {
                            div {
                                b { (time) }
                                p.muted { (on) }
                            }
                            div.actions {
                                form method="post" action={ "/schedules/" (s.id) "/run" } { button { "Run now" } }
                                (confirm("Delete", "Delete this schedule", &format!("/schedules/{}/delete", s.id)))
                            }
                        }
                    }
                }
            }
            section {
                h2 { "Add a schedule" }
                @if data.devices.is_empty() { p.empty { "No displays yet." } }
                @else {
                    form.card method="post" {
                        label { "Time" input type="time" name="time" required; }
                        fieldset { legend { "Days" } div.actions { @for (i, d) in DAYS.iter().enumerate() { label.inline { input type="checkbox" name="day" value=(i) checked; (d) } } } }
                        label { "What to do" select name="action" {
                            @for (id, name) in &plugins { option value={ "show:" (id) } { "Show " (name) } }
                            option value="home" { "Show the home screen" }
                            option value="brightness" { "Set the brightness below" }
                            option value="restart" { "Restart" }
                        } }
                        label { "Brightness in %, only for that choice" input type="number" name="brightness" min="2" max="100" value="20"; }
                        fieldset { legend { "Displays" } (choose(&data, app, |_, _| true, |_, _| html! {})) }
                        button.primary { "Add schedule" }
                    }
                }
            }
        },
    )
}

fn confirm(what: &str, yes: &str, action: &str) -> Markup {
    html! { details { summary.button.danger { (what) } form method="post" action=(action) { button.danger { (yes) } } } }
}

fn missing(app: &App, data: &Data, what: &str) -> Html<String> {
    page(app, data, "Not found", "", None, &Query::new(), html! { h1 { "Not found" } p { "There is no such " (what) "." } })
}

pub fn live(app: &App, id: &str) -> Html<String> {
    frame(
        4,
        html! {
            @if app.live(id).is_some() {
                form method="post" action={ "/d/" (id) "/live" } { input type="image" src={ "/d/" (id) "/screen.bmp?" (now()) } alt="Current contents of the display. Click to tap."; }
            } @else { p { "Offline" } }
        },
    )
}

pub fn log(app: &App, id: &str) -> Html<String> {
    let lines: Vec<String> = app.live(id).map(|l| l.log.lock().unwrap().iter().rev().cloned().collect()).unwrap_or_default();
    frame(5, html! { pre { @for l in &lines { (l) "\n" } } })
}

fn fields(schema: &Value, values: &dyn Fn(&str) -> Value, has_secret: &dyn Fn(&str) -> bool) -> Markup {
    html! {
        @for s in schema.as_array().into_iter().flatten() {
            @let key = text(&s["key"]);
            @let label = text(&s["label"]);
            @let v = values(key);
            @let shown = v.as_str().map_or_else(|| if v.is_null() { String::new() } else { v.to_string() }, str::to_owned);
            @match text(&s["type"]) {
                "bool" => label.inline { input type="checkbox" name=(key) value="1" checked[v == true]; (label) },
                "lines" => label { (label) textarea name=(key) rows="7" { "\n" (shown) } },
                "number" => label { (label) input type="number" step="any" name=(key) value=(shown) required; },
                "secret" => label { (label) input type="password" name=(key) autocomplete="off" placeholder=[has_secret(key).then_some("Saved. Leave empty to keep it.")]; },
                _ => label { (label) input name=(key) value=(shown) autocomplete="off"; },
            }
        }
    }
}

pub fn plugin_settings(app: &App, id: &str, plugin: &str, q: &Query) -> Html<String> {
    let data = app.data.lock().unwrap();
    let Some((d, p)) = data.devices.get(id).and_then(|d| Some((d, d.plugin(plugin)?))) else { return missing(app, &data, "plugin") };
    let shared = d.installed.contains_key(plugin) && data.plugins.get(plugin).is_some_and(|l| !l.settings.is_empty());
    page(
        app,
        &data,
        text(&p["name"]),
        "/plugins",
        None,
        q,
        html! {
            h1 { (text(&p["name"])) " on " a href={ "/d/" (id) } { (d.name(id)) } }
            @if shared { p.toast { "This plugin has shared settings in the " a href={ "/plugins/" (plugin) } { "library" } ". Saving those again replaces what you enter here." } }
            form.card method="post" {
                (fields(&p["settings"], &|k| p["values"][k].clone(), &|k| p["secrets"].as_array().is_some_and(|s| s.iter().any(|s| s == k))))
                button.primary { "Save settings" }
            }
        },
    )
}

// ---- library

const TEMPLATE: &str = r#"return {
  name = "My plugin", version = "1.0", description = "What it does",
  settings = {
    { key = "greeting", label = "Greeting", type = "text", default = "Hello" },
  },
  start = function(cfg)
    ui.label { x = 12, y = 12, w = ui.width - 24, size = 28, text = cfg.greeting }
  end,
}
"#;

pub fn library(app: &App, q: &Query) -> Html<String> {
    let data = app.data.lock().unwrap();
    let list: Vec<&String> = data
        .plugins
        .keys()
        .filter(|id| {
            let mut texts = vec![id.as_str(), data.plugin_name(id), data.describe(id).map_or("", |p| text(&p["description"]))];
            texts.extend(data.devices.iter().filter(|(_, d)| d.installed.contains_key(*id)).map(|(dev, d)| d.name(dev)));
            matches(wanted(q), &texts)
        })
        .collect();
    page(
        app,
        &data,
        "Plugins",
        "/plugins",
        None,
        q,
        html! {
            div.head {
                h1 { "Plugins" }
                @if !data.plugins.is_empty() { (search(q, "/plugins", "plugins", "Name, description, display", false, html! {})) }
            }
            p { "Displays keep the plugins you assign to them up to date by themselves." }
            @if data.plugins.is_empty() { p.empty { "The library is empty. Upload .lua files, or copy a plugin from a display." } }
            (found(q, list.len(), data.plugins.len(), "plugins"))
            @if !list.is_empty() {
                ul.lines.card {
                    @for id in list {
                        @let info = data.describe(id);
                        @let count = data.devices.values().filter(|d| d.installed.contains_key(id)).count();
                        li {
                            div {
                                a href={ "/plugins/" (id) } { b { (data.plugin_name(id)) } } " " span.muted { (info.map_or("", |p| text(&p["version"]))) }
                                p.muted { (info.map_or("Details appear once a display has installed it.", |p| text(&p["description"]))) }
                            }
                            span { (count) " of " (data.devices.len()) " displays" }
                        }
                    }
                }
            }
            div.detail.even {
                section {
                    h2 { "Upload" }
                    form.card method="post" enctype="multipart/form-data" {
                        label { ".lua files" input type="file" name="file" accept=".lua" multiple required; }
                        p.muted { "The file name is the plugin's ID. The same name replaces the older version." }
                        button.primary { "Upload plugins" }
                    }
                }
                section {
                    h2 { "Write a new one" }
                    form.card method="post" action="/plugins/save" {
                        label { "ID" input name="id" pattern="[a-z0-9_\\-]{1,24}" required title="a-z, 0-9, - and _, up to 24 characters"; }
                        label { "Source" textarea.source name="source" rows="14" spellcheck="false" required { "\n" (TEMPLATE) } }
                        button.primary { "Add plugin" }
                    }
                }
            }
        },
    )
}

fn choose(data: &Data, app: &App, checked: impl Fn(&str, &Device) -> bool, extra: impl Fn(&str, &Device) -> Markup) -> Markup {
    html! {
        @for (id, d) in by_name(data) {
            label.inline { input type="checkbox" name="device" value=(id) checked[checked(id, d)]; span { (d.name(id)) " " span.muted { @if app.live(id).is_none() { "offline " } (extra(id, d)) } } }
        }
    }
}

pub fn plugin(app: &App, id: &str, q: &Query) -> Html<String> {
    let data = app.data.lock().unwrap();
    let Some(p) = data.plugins.get(id) else { return missing(app, &data, "plugin") };
    let info = data.describe(id);
    let act = |path: &str| format!("/plugins/{id}/{path}");
    page(
        app,
        &data,
        data.plugin_name(id),
        "/plugins",
        None,
        q,
        html! {
            h1 { (data.plugin_name(id)) }
            @if let Some(i) = info { p.muted { (text(&i["version"])) ". " (text(&i["description"])) } }
            div.detail.even {
                div {
                    section {
                        h2 { "Displays with this plugin" }
                        @if data.devices.is_empty() { p.empty { "No displays yet." } }
                        @else {
                            form.card method="post" action=(act("devices")) {
                                (choose(&data, app, |_, d| d.installed.contains_key(id), |dev, d| html! {
                                    @if let Some(e) = plugin_errors(app, dev).get(id) { span.error { (e) } }
                                    @else if d.installed.contains_key(id) { @if d.plugin(id).is_some_and(|x| x["hash"] == p.hash.as_str()) { "up to date" } @else { "update pending" } }
                                    @else if d.plugin(id).is_some() { "has its own copy, which would be replaced" }
                                }))
                                button.primary { "Save displays" }
                            }
                            form method="post" action=(act("show")) { button { "Show on every display that has it" } }
                        }
                    }
                    section {
                        h2 { "Shared settings" }
                        @match info {
                            None => p { "Available once a display has installed this version." },
                            Some(i) if i["settings"].as_array().is_none_or(|s| s.is_empty()) => p { "This plugin has no settings." },
                            Some(i) => {
                                p { @if p.settings.is_empty() { "Off: each display has its own settings. Save this form to use the same ones everywhere." } @else { "On: every display with this plugin gets these." } }
                                form.card method="post" action=(act("settings")) {
                                    (fields(&i["settings"], &|k| p.settings.get(k).cloned().unwrap_or_else(|| i["settings"].as_array().into_iter().flatten().find(|s| s["key"] == k).map(|s| s["default"].clone()).unwrap_or_default()), &|k| p.settings.contains_key(k)))
                                    button.primary { "Save for all displays" }
                                }
                                @if !p.settings.is_empty() { form method="post" action=(act("unshare")) { button { "Stop sharing settings" } } }
                            }
                        }
                    }
                    section {
                        h2 { "Delete" }
                        (confirm("Delete plugin", "Yes, from the library and every display it was assigned to", &act("delete")))
                    }
                }
                section {
                    h2 { "Source" }
                    @if data.bundled.contains(id) { p.muted { "Comes with the hub, which restores it at every start and keeps your version as a .moved file. To go on using changes, save them as a new plugin with another ID." } }
                    form method="post" action="/plugins/save" {
                        input type="hidden" name="id" value=(id);
                        textarea.source name="source" rows="34" spellcheck="false" aria-label="Source" { "\n" (p.source) }
                        button.primary { "Save and update displays" }
                    }
                }
            }
        },
    )
}

// ---- firmware

pub fn firmware(app: &App, q: &Query) -> Html<String> {
    let data = app.data.lock().unwrap();
    let rollout = app.rollout.lock().unwrap();
    let running = rollout.as_ref().is_some_and(|r| r.running);
    let mut list: Vec<_> = data.firmware.iter().collect();
    list.sort_by_key(|(_, f)| std::cmp::Reverse(f.added));
    page(
        app,
        &data,
        "Firmware",
        "/firmware",
        running.then_some(4),
        q,
        html! {
            h1 { "Firmware" }
            p { "The first display is updated alone, the others then four at a time. If one fails, no further display is started, and the failed one returns to its old version by itself." }
            @if let Some(r) = rollout.as_ref() {
                section {
                    h2 { "Update to " (r.version) @if r.running { ", running" } @else { ", finished" } }
                    ul.lines.card {
                        @for (id, p) in &r.items {
                            li {
                                span { (data.devices.get(id).map_or(id.as_str(), |d| d.name(id))) }
                                @match p {
                                    Progress::Waiting => span.muted { "Waiting" },
                                    Progress::Updating => span.muted { span.st.started { "Updating" } " up to two minutes" },
                                    Progress::Done => span.st.success { "Done" },
                                    Progress::Failed(e) => span.error { span.st.failure { "Failed" } " " (e) },
                                    Progress::Skipped => span.muted { "Skipped" },
                                }
                            }
                        }
                    }
                }
            }
            @for (sha, f) in list {
                section {
                    h2 { "Version " (f.version) }
                    p.muted { (f.size / 1024) " KB, uploaded " (ago(f.added)) }
                    @if data.devices.is_empty() { p { "No displays yet." } }
                    @else if !running {
                        form.card method="post" action={ "/firmware/" (sha) "/install" } {
                            (choose(&data, app, |id, d| app.live(id).is_some() && text(&d.state["version"]) != f.version, |_, d| html! { "has " (text(&d.state["version"])) }))
                            button.primary { "Install " (f.version) }
                        }
                    }
                    @if !running { (confirm("Delete file", "Yes, delete it from the hub", &format!("/firmware/{sha}/delete"))) }
                }
            }
            section {
                h2 { "Upload a version" }
                form.card method="post" enctype="multipart/form-data" {
                    label { "firmware.bin" input type="file" name="file" accept=".bin" required; }
                    button.primary { "Upload firmware" }
                }
            }
        },
    )
}
