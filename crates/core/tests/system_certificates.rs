//! HTTPS through a program that replaces certificates with its own (a GitHub
//! accelerator, an antivirus that scans HTTPS): its root certificate is in
//! the system's store, so the request works, as it does in a browser. One
//! that nobody installed is still refused, with the reason in plain words.

use ludonimbus_core::web;
use rcgen::{BasicConstraints, Certificate, CertificateParams, IsCa, KeyPair};
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;

/// A root certificate of one's own, as such a program makes when it's set up.
struct Root {
    cert: Certificate,
    key: KeyPair,
}

fn root(name: &str) -> Root {
    let mut params = CertificateParams::new(Vec::new()).unwrap();
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.distinguished_name.push(rcgen::DnType::CommonName, name);
    let key = KeyPair::generate().unwrap();
    Root { cert: params.self_signed(&key).unwrap(), key }
}

/// Answers on this computer with a certificate that `root` signed. Returns the address.
fn server(root: &Root) -> String {
    let key = KeyPair::generate().unwrap();
    let cert = CertificateParams::new(vec!["127.0.0.1".to_string()]).unwrap().signed_by(&key, &root.cert, &root.key).unwrap();
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert.der().clone()], PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der())))
        .unwrap();
    let config = Arc::new(config);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for tcp in listener.incoming().flatten() {
            let _ = tcp.set_read_timeout(Some(Duration::from_secs(10)));
            let mut s = rustls::StreamOwned::new(rustls::ServerConnection::new(config.clone()).unwrap(), tcp);
            // A refused certificate ends here.
            if s.read(&mut [0u8; 4096]).is_err() {
                continue;
            }
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
            s.conn.send_close_notify();
            let _ = s.flush();
        }
    });
    format!("https://127.0.0.1:{port}/")
}

fn get(url: &str) -> Result<String, ureq::Error> {
    Ok(web::builder().timeout(Duration::from_secs(10)).build().get(url).call()?.into_string()?)
}

#[test]
fn trusts_what_the_system_trusts() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("roots.pem");
    // Stands in for the system's store, on every system.
    std::env::set_var("SSL_CERT_FILE", &store);

    let installed = root("Accelerator");
    std::fs::write(&store, installed.cert.pem()).unwrap();
    assert_eq!(get(&server(&installed)).expect("its root certificate is in the system's store"), "ok");

    let unknown = root("Nobody");
    let address = server(&unknown);
    let refused = get(&address).expect_err("nobody vouches for it");
    assert!(refused.to_string().contains("UnknownIssuer"), "{refused}");
    let reason = web::reason(&refused);
    assert!(reason.contains("127.0.0.1") && !reason.contains("UnknownIssuer"), "{reason}");

    // Installed while the app runs: the next attempt works.
    std::fs::write(&store, installed.cert.pem() + &unknown.cert.pem()).unwrap();
    assert_eq!(get(&address).expect("installed by now"), "ok");

    // Any other failure is told as it was.
    let closed = get("https://127.0.0.1:1/").expect_err("nothing listens there");
    assert_eq!(web::reason(&closed), closed.to_string());
}
