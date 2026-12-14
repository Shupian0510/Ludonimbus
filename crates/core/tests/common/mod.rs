//! Shared by the tests that run a WebDAV server of their own (`dav-server`).

use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};

/// The request, read to its end before anything answers it. `dav-server`
/// refuses some requests without reading them (a `PUT` into a folder that
/// isn't there), and hyper then closes the connection, which the next request
/// is already being sent on: it failed now and then, more often on a busy
/// machine. One that breaks off stays an error, not a short file.
pub async fn whole(req: hyper::Request<Incoming>) -> Result<hyper::Request<Full<Bytes>>, hyper::Error> {
    let (parts, body) = req.into_parts();
    let body = body.collect().await?.to_bytes();
    Ok(hyper::Request::from_parts(parts, Full::new(body)))
}
