// Copyright (C) 2026 RayvenClaw
// SPDX-License-Identifier: GPL-3.0-only
//! Finds and downloads released firmware when somebody asks for it. The hub contacts nobody by itself.

use crate::store::{MAX_FIRMWARE, Release, sha256, version_key};
use serde::Deserialize;
use std::time::Duration;
use ureq::tls::{Certificate, PemItem, RootCerts, TlsConfig, parse_pem};

/// The newest 100, without drafts.
pub const RELEASES: &str = "https://api.github.com/repos/RayvenClaw/cydm/releases?per_page=100";
/// In the image, and on most Linux systems. SSL_CERT_FILE names another one.
const ROOTS: &str = "/etc/ssl/certs/ca-certificates.crt";

/// What GitHub says about a release, as far as it matters here.
#[derive(Deserialize)]
struct Found {
    tag_name: String,
    html_url: String,
    prerelease: bool,
    published_at: Option<String>,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: usize,
    browser_download_url: String,
    digest: Option<String>,
}

/// The releases that have firmware, newest first. Blocks, so it belongs on a thread of its own, like firmware().
pub fn releases(url: &str) -> Result<Vec<Release>, String> {
    let found: Vec<Found> =
        serde_json::from_slice(&get(url, 16 << 20)?).map_err(|e| format!("Could not read the list of versions from GitHub: {e}"))?;
    let mut list: Vec<Release> = found
        .into_iter()
        .filter_map(|r| {
            let a = r.assets.into_iter().find(|a| a.name == "firmware.bin")?;
            Some(Release {
                version: r.tag_name.strip_prefix('v').unwrap_or(&r.tag_name).to_owned(),
                tag: r.tag_name,
                date: r.published_at.unwrap_or_default().chars().take(10).collect(),
                page: r.html_url,
                early: r.prerelease,
                size: a.size,
                url: a.browser_download_url,
                sha: a.digest.and_then(|d| d.strip_prefix("sha256:").map(str::to_owned)),
            })
        })
        .collect();
    list.sort_by(|a, b| version_key(&b.version).cmp(&version_key(&a.version)));
    Ok(list)
}

pub fn firmware(r: &Release) -> Result<Vec<u8>, String> {
    let bin = get(&r.url, MAX_FIRMWARE as u64 + 1)?;
    if r.sha.as_ref().is_some_and(|sha| *sha != sha256(&bin)) {
        return Err(format!("The download of version {} is damaged. Try again.", r.version));
    }
    Ok(bin)
}

fn get(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    let file = std::env::var("SSL_CERT_FILE").unwrap_or(ROOTS.into());
    let pem = std::fs::read(&file).map_err(|e| format!("Could not read the root certificates in {file}: {e}"))?;
    let roots: Vec<Certificate<'static>> = parse_pem(&pem)
        .filter_map(|i| match i {
            Ok(PemItem::Certificate(c)) => Some(c),
            _ => None,
        })
        .collect();
    // Deprecated for having no post-quantum algorithms. The other provider needs cmake to build, and GitHub does not ask for them.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default(); // refused the second time
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(120)))
        .timeout_connect(Some(Duration::from_secs(10)))
        .user_agent("cydm-hub")
        .tls_config(TlsConfig::builder().root_certs(RootCerts::new_with_certs(&roots)).build())
        .build()
        .new_agent();
    let mut r = agent.get(url).call().map_err(|e| match e {
        ureq::Error::StatusCode(403 | 429) => "GitHub accepts no more requests from this address for now. Try again in an hour.".to_owned(),
        e => format!("Could not reach GitHub: {e}"),
    })?;
    r.body_mut().with_config().limit(limit).read_to_vec().map_err(|e| format!("The download failed: {e}"))
}
