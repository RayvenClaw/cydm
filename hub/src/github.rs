// Copyright (C) 2026 RayvenClaw
// SPDX-License-Identifier: GPL-3.0-only
//! Downloads the newest firmware when somebody asks for it. The hub contacts nobody by itself.

use crate::store::MAX_FIRMWARE;
use std::time::Duration;
use ureq::tls::{Certificate, PemItem, RootCerts, TlsConfig, parse_pem};

/// Where the release workflow puts the newest version.
pub const LATEST: &str = "https://github.com/RayvenClaw/cydm/releases/latest/download/firmware.bin";
/// In the image, and on most Linux systems. SSL_CERT_FILE names another one.
const ROOTS: &str = "/etc/ssl/certs/ca-certificates.crt";

/// Blocks, so it belongs on a thread of its own.
pub fn download(url: &str) -> Result<Vec<u8>, String> {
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
    let mut r = agent.get(url).call().map_err(|e| format!("Could not get the firmware from GitHub: {e}"))?;
    r.body_mut().with_config().limit(MAX_FIRMWARE as u64 + 1).read_to_vec().map_err(|e| format!("The download failed: {e}"))
}
