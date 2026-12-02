//! What the big screen needs to be set up with a controller alone
//! (app/src/handheld/): its own file browser, and QR codes that take a step
//! to a phone (a page to open there, a code to enter there).

use super::{blocking, CmdResult};
use ludonimbus_core::browse::{self, DirListing};

/// A folder's folders, and the files with one of `exts` (see
/// [`browse::list`]); the home folder when `path` is empty.
#[tauri::command]
pub async fn browse_dir(path: Option<String>, exts: Option<Vec<String>>, hidden: bool) -> CmdResult<DirListing> {
    blocking(move || browse::list(path.as_deref(), exts.as_deref(), hidden)).await
}

/// `text` (a web address) as a QR code, an SVG image.
#[tauri::command]
pub fn qr_svg(text: String) -> CmdResult<String> {
    use qrcode::render::svg;
    let code = qrcode::QrCode::new(text.as_bytes()).map_err(|e| e.to_string())?;
    Ok(code.render::<svg::Color>().min_dimensions(240, 240).quiet_zone(true).dark_color(svg::Color("#000000")).light_color(svg::Color("#ffffff")).build())
}

#[cfg(test)]
mod tests {
    #[test]
    fn qr_codes_are_svg() {
        let s = super::qr_svg("https://www.jianguoyun.com/d/home#/safety".into()).unwrap();
        assert!(s.contains("<svg") && s.contains("</svg>"));
    }
}
