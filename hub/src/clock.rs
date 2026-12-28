// Copyright (C) 2026 RayvenClaw
// SPDX-License-Identifier: GPL-3.0-only
//! What happens by itself: schedules, rotation, measurements, and noticing that a display is gone.

use crate::App;
use crate::fleet::{Live, refresh};
use crate::store::{Action, Data, Device, Schedule, now};
use serde_json::json;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

/// A display that restarts or updates is back sooner than this.
const GONE: u64 = 90;
/// A display that is away when a schedule is due still gets it if it returns within this many minutes.
const LATE: u64 = 10;
pub const SAMPLE: u64 = 300;
const SAMPLES: usize = 288;

/// Wi-Fi signal in dBm and free memory in KB, every five minutes for a day.
// ponytail: only in memory, so a hub restart empties the graphs; append to a file if they need to survive that.
pub type History = VecDeque<(u64, i64, i64)>;

pub async fn run(app: Arc<App>) {
    // Displays that were connected before a hub restart get the time to come back.
    let start = now();
    loop {
        tokio::time::sleep(Duration::from_secs(5)).await;
        tick(&app, now(), now().saturating_sub(start) > GONE);
    }
}

pub fn tick(app: &Arc<App>, t: u64, settled: bool) {
    let mut events = Vec::new();
    let mut orders = Vec::new();
    let due = {
        let data = app.data.lock().unwrap();
        let mut history = app.history.lock().unwrap();
        history.retain(|id, _| data.devices.contains_key(id));
        for (id, d) in &data.devices {
            let live = app.live(id);
            match (&live, d.away) {
                (None, None) if settled && t.saturating_sub(d.last_seen) > GONE => events.push((id.clone(), Some(d.last_seen))),
                (Some(_), Some(_)) => events.push((id.clone(), None)),
                _ => {}
            }
            let Some(live) = live else { continue };
            let h = history.entry(id.clone()).or_default();
            if let (Some(rssi), Some(heap)) = (d.state["rssi"].as_i64(), d.state["heap"].as_i64())
                && h.back().is_none_or(|s| t >= s.0 + SAMPLE)
            {
                h.push_back((t, rssi, heap / 1024));
                h.drain(..h.len().saturating_sub(SAMPLES));
            }
            if let Some(next) = rotate(d, &live, t) {
                orders.push((id.clone(), live, Action::Show(next), "Rotation"));
            }
        }
        due(&data, t)
    };
    for (_, id, _, action) in &due {
        if let Some(l) = app.live(id) {
            orders.push((id.clone(), l, action.clone(), "Schedule"));
        }
    }
    if !events.is_empty() || !due.is_empty() {
        let saved = app.change(|d| {
            for (id, away) in events {
                let Some(dev) = d.devices.get_mut(&id) else { continue };
                let before = std::mem::replace(&mut dev.away, away);
                match (away, before) {
                    (Some(_), _) => d.event(&id, true, "Went offline".into()),
                    (_, Some(since)) => {
                        d.event(&id, false, format!("Back online after {}", crate::pages::duration(t.saturating_sub(since))))
                    }
                    _ => {}
                }
            }
            for (schedule, id, occurrence, _) in due {
                if app.live(&id).is_some()
                    && let Some(s) = d.schedules.iter_mut().find(|s| s.id == schedule)
                {
                    s.done.insert(id, occurrence);
                }
            }
        });
        if let Err(e) = saved {
            eprintln!("{e}");
        }
    }
    for (id, live, action, why) in orders {
        let app = app.clone();
        tokio::spawn(async move {
            if let Err(e) = perform(&app, &id, &live, &action).await {
                let _ = app.change(|d| d.event(&id, true, format!("{why}: {e}")));
            }
        });
    }
}

pub async fn perform(app: &App, id: &str, live: &Live, action: &Action) -> Result<(), String> {
    match action {
        Action::Show(plugin) => live.order("POST", "/api/run", &format!("id={plugin}"), "").await?,
        Action::Brightness(b) => live.order("POST", "/api/device", "", json!({"brightness": b}).to_string()).await?,
        Action::Restart => return live.order("POST", "/api/restart", "", "").await,
    }
    refresh(app, id, live).await
}

/// The plugin to show next. While something outside the list is on screen, somebody chose it, so the rotation waits.
fn rotate(d: &Device, live: &Live, t: u64) -> Option<String> {
    let r = d.rotation.as_ref()?;
    let mut turned = live.turned.lock().unwrap();
    let active = d.state["active"].as_str()?;
    if turned.0 != active {
        *turned = (active.to_owned(), t);
    }
    let there: Vec<&String> = r.plugins.iter().filter(|p| d.plugin(p).is_some()).collect();
    let at = there.iter().position(|p| *p == active)?;
    if there.len() < 2 || t < turned.1 + r.minutes * 60 {
        return None;
    }
    turned.1 = t; // not again before the display had the time to switch
    Some(there[(at + 1) % there.len()].clone())
}

/// Schedule, display, minute it was meant for, and what to do.
fn due(data: &Data, t: u64) -> Vec<(u64, String, u64, Action)> {
    let mut out = Vec::new();
    for s in &data.schedules {
        for id in &s.devices {
            let Some(d) = data.devices.get(id) else { continue };
            let tz = d.state["device"]["tz"].as_str().unwrap_or("");
            let hit = (0..=LATE).map(|ago| (t / 60).saturating_sub(ago)).find(|&m| matches(s, tz, m));
            if let Some(m) = hit
                && m * 60 >= s.created
                && s.done.get(id).is_none_or(|&done| done < m)
            {
                out.push((s.id, id.clone(), m, s.action.clone()));
            }
        }
    }
    out
}

fn matches(s: &Schedule, tz: &str, minute: u64) -> bool {
    let local = minute as i64 * 60 + offset(tz, minute as i64 * 60);
    let weekday = (local.div_euclid(86400) + 3).rem_euclid(7); // 0 = Monday; 1970 began on a Thursday
    local.rem_euclid(86400) / 60 == s.minute as i64 && s.days >> weekday & 1 == 1
}

// ---- POSIX time zones, as the displays use them

/// Seconds to add to UTC. An unreadable zone counts as UTC.
pub fn offset(tz: &str, utc: i64) -> i64 {
    zone(tz, utc).unwrap_or(0)
}

/// `CET-1CEST,M3.5.0,M10.5.0/3`. The rarely used rules that count days (J60) are not supported and mean no summer time.
fn zone(tz: &str, utc: i64) -> Option<i64> {
    let (names, rules) = tz.split_once(',').unwrap_or((tz, ""));
    let rest = skip_name(names)?;
    let cut = rest.find(|c: char| !c.is_ascii_digit() && !"+-:".contains(c)).unwrap_or(rest.len());
    let std = -seconds(&rest[..cut])?;
    if cut == rest.len() {
        return Some(std);
    }
    let own = skip_name(&rest[cut..])?;
    let dst = if own.is_empty() { std + 3600 } else { -seconds(own)? };
    let Some((from, to)) = rules.split_once(',') else { return Some(std) };
    let year = civil_year((utc + std).div_euclid(86400));
    let (Some(from), Some(to)) = (change(from, year), change(to, year)) else { return Some(std) };
    let (from, to) = (from - std, to - dst);
    // South of the equator the year begins and ends in summer.
    let summer = if from < to { (from..to).contains(&utc) } else { !(to..from).contains(&utc) };
    Some(if summer { dst } else { std })
}

fn skip_name(s: &str) -> Option<&str> {
    if let Some(quoted) = s.strip_prefix('<') {
        return quoted.split_once('>').map(|(_, rest)| rest);
    }
    let n = s.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(s.len());
    (n >= 3).then(|| &s[n..])
}

fn seconds(s: &str) -> Option<i64> {
    let (sign, s) = s.strip_prefix('-').map_or((1, s.strip_prefix('+').unwrap_or(s)), |r| (-1, r));
    let mut total = 0;
    for (part, unit) in s.split(':').zip([3600, 60, 1]) {
        total += part.parse::<u32>().ok().filter(|&n| n <= 167)? as i64 * unit;
    }
    Some(sign * total)
}

/// Local seconds since 1970 of `Mmonth.week.day/time` in a year. Week 5 is the last one.
fn change(rule: &str, year: i64) -> Option<i64> {
    let (day, time) = rule.split_once('/').unwrap_or((rule, "2"));
    let mut n = day.strip_prefix('M')?.split('.').map(|n| n.parse::<i64>().ok());
    let (month, week, weekday) = (n.next()??, n.next()??, n.next()??);
    if !(1..=12).contains(&month) || !(1..=5).contains(&week) || !(0..=6).contains(&weekday) {
        return None;
    }
    let first = days(year, month);
    let next = if month == 12 { days(year + 1, 1) } else { days(year, month + 1) };
    let mut d = first + (weekday - (first + 4)).rem_euclid(7) + (week - 1) * 7;
    if d >= next {
        d -= 7;
    }
    Some(d * 86400 + seconds(time)?)
}

/// Days from 1970 to the first of a month.
fn days(year: i64, month: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * ((month + 9) % 12) + 2) / 5;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}

fn civil_year(day: i64) -> i64 {
    let guess = 1970 + day.div_euclid(366);
    (guess..).find(|&y| days(y + 1, 1) > day).unwrap_or(guess)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_time_follows_summer_time() {
        let cet = "CET-1CEST,M3.5.0,M10.5.0/3";
        // 2026-03-29 01:00 UTC and 2026-10-25 01:00 UTC
        assert_eq!((offset(cet, 1774745999), offset(cet, 1774746000)), (3600, 7200));
        assert_eq!((offset(cet, 1792889999), offset(cet, 1792890000)), (7200, 3600));
        // Sydney: summer from 2026-10-03 16:00 UTC, over on 2026-04-04 16:00 UTC
        let sydney = "AEST-10AEDT,M10.1.0,M4.1.0/3";
        assert_eq!((offset(sydney, 1775318399), offset(sydney, 1775318400)), (39600, 36000));
        assert_eq!((offset(sydney, 1791043199), offset(sydney, 1791043200)), (36000, 39600));
        assert_eq!(offset("<+0545>-5:45", 0), 20700);
        assert_eq!(offset("EST5EDT,M3.2.0,M11.1.0", 1774746000), -14400);
        for bad in ["", "?", "CET", "CET-1CEST,J60,J300", "CET-1CEST,M13.9.9,M1.1.1"] {
            offset(bad, 1774746000);
        }
    }

    #[test]
    fn a_schedule_runs_once_per_display_and_not_for_the_past() {
        let mut data = Data::default();
        let d = Device { state: json!({"device": {"tz": "CET-1CEST,M3.5.0,M10.5.0/3"}}), ..Default::default() };
        data.devices.insert("a".into(), d);
        let monday_22 = 1798491600; // 2026-12-28 21:00 UTC, a Monday
        data.schedules.push(Schedule {
            id: 1,
            minute: 22 * 60,
            days: 1,
            devices: ["a".to_owned()].into(),
            action: Action::Restart,
            created: monday_22 - 100,
            done: Default::default(),
        });
        let count = |data: &Data, t| due(data, t).len();
        assert_eq!((count(&data, monday_22 - 1), count(&data, monday_22), count(&data, monday_22 + 400)), (0, 1, 1));
        assert_eq!((count(&data, monday_22 + 700), count(&data, monday_22 + 86400)), (0, 0), "too late, wrong day");
        let minute = due(&data, monday_22 + 400)[0].2;
        data.schedules[0].done.insert("a".into(), minute);
        assert_eq!((count(&data, monday_22 + 460), count(&data, monday_22 + 7 * 86400)), (0, 1));
        data.schedules[0].done.clear();
        data.schedules[0].created = monday_22 + 200;
        assert_eq!(count(&data, monday_22 + 400), 0, "made after its time");
    }
}
