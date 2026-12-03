//! The HTTP client every request goes through.
//!
//! It trusts the root certificates compiled in (Mozilla's) and those of the
//! system's store, as browsers do. Programs that replace certificates with
//! their own (GitHub accelerators, antivirus that scans HTTPS, company
//! proxies) and private servers have their root certificate in that store:
//! without it every request they handle fails with `UnknownIssuer`. The
//! compiled ones stay because Windows adds a root to its store only once
//! something needed it.

use rustls::{ClientConfig, RootCertStore};
use std::sync::{Arc, Mutex, PoisonError};

/// What to make a request with, in place of `ureq::AgentBuilder::new()`
/// (crates/clippy.toml refuses that one).
#[allow(clippy::disallowed_methods)]
pub fn builder() -> ureq::AgentBuilder {
    ureq::AgentBuilder::new().tls_connector(Arc::new(Tls))
}

/// Reads the certificates when the first connection needs them, so plain
/// HTTP on this computer costs nothing.
struct Tls;

impl ureq::TlsConnector for Tls {
    fn connect(&self, dns_name: &str, io: Box<dyn ureq::ReadWrite>) -> Result<Box<dyn ureq::ReadWrite>, ureq::Error> {
        let connected = ureq::TlsConnector::connect(&config(), dns_name, io);
        if connected.is_err() {
            // The program may have been installed while this one runs (for
            // weeks, in the tray): the next attempt reads the store again.
            *CONFIG.lock().unwrap_or_else(PoisonError::into_inner) = None;
        }
        connected
    }
}

static CONFIG: Mutex<Option<Arc<ClientConfig>>> = Mutex::new(None);

fn config() -> Arc<ClientConfig> {
    let mut config = CONFIG.lock().unwrap_or_else(PoisonError::into_inner);
    config
        .get_or_insert_with(|| {
            let config = ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .expect("ring supports the default versions")
                .with_root_certificates(roots())
                .with_no_client_auth();
            Arc::new(config)
        })
        .clone()
}

fn roots() -> RootCertStore {
    let mut roots = RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    // It unwraps what Windows says about each certificate: one that can't be
    // read must not take every request down.
    if let Ok(system) = std::panic::catch_unwind(rustls_native_certs::load_native_certs) {
        roots.add_parsable_certificates(system.certs);
    }
    roots
}

/// Why a request failed, to show: a certificate nobody vouches for is told in
/// plain words, anything else as `ureq` puts it.
pub fn reason(e: &ureq::Error) -> String {
    let text = e.to_string();
    let host = match e {
        ureq::Error::Transport(t) if text.contains("UnknownIssuer") => t.url().and_then(|u| u.host_str()),
        _ => None,
    };
    let Some(host) = host else { return text };
    crate::tr!(
        "{host} 的证书不受信任，可能被加速器、代理或杀毒软件换掉了。关掉它，或者装好它的根证书，再试一次",
        "The certificate of {host} isn't trusted; an accelerator, proxy or antivirus may have replaced it. Turn that off, or install its root certificate, and try again"
    )
}
