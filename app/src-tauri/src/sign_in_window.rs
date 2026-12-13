//! What the windows of the sign-in pages have in common (`quark_login.rs`,
//! `baidu_login.rs`, `epic_login.rs`): they are private, and on Linux their
//! pages get no media.
//!
//! The Linux builds come without GStreamer's plugins, which WebKitGTK plays
//! media with. Without them, the process that shows a page ends at the first
//! `<video>` that is given something to play, and the window stays empty.
//! Quark's page has such videos (seen on 2026-12-13). With media turned off,
//! WebKit makes elements of no known kind of them, and a page's scripts stop
//! where they call a video's functions: [`NOTHING_TO_PLAY`] adds those, and
//! they do nothing.

use tauri::{AppHandle, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Wry};

#[cfg(target_os = "linux")]
const NOTHING_TO_PLAY: &str = "(() => {
  const nothing = { play: () => Promise.resolve(), pause() {}, load() {}, canPlayType: () => '' };
  for (const name in nothing) {
    if (!(name in HTMLUnknownElement.prototype)) HTMLUnknownElement.prototype[name] = nothing[name];
  }
})();";

/// Open the window `label` with the page at `url`; `with` sets what differs
/// (the title, the size, what happens as pages load).
pub fn open<'a>(
    app: &'a AppHandle,
    label: &str,
    url: Url,
    with: impl FnOnce(WebviewWindowBuilder<'a, Wry, AppHandle>) -> WebviewWindowBuilder<'a, Wry, AppHandle>,
) -> tauri::Result<WebviewWindow> {
    #[cfg(not(target_os = "linux"))]
    {
        with(WebviewWindowBuilder::new(app, label, WebviewUrl::External(url)).incognito(true)).build()
    }
    #[cfg(target_os = "linux")]
    {
        use webkit2gtk::{SettingsExt, WebViewExt};
        // The page itself is only opened once media is off.
        let empty = WebviewUrl::External("about:blank".parse().expect("an address"));
        let builder = WebviewWindowBuilder::new(app, label, empty).incognito(true).initialization_script_for_all_frames(NOTHING_TO_PLAY);
        let window = with(builder).build()?;
        window.with_webview(|w| {
            if let Some(settings) = w.inner().settings() {
                settings.set_enable_media(false);
            }
        })?;
        window.navigate(url)?;
        Ok(window)
    }
}
