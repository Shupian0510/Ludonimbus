//! `ludonimbus-agent`: Ludonimbus without a window, for Steam Deck Game Mode
//! and other screens without a desktop (docs/archive/plan-platforms.md §2.1). Run by
//! `systemd --user` (see `scripts/install-linux.sh`). Everything it does is
//! in `ludonimbus_core::headless`, which the app also runs with `--agent`.

fn main() {
    // Inside the Flatpak: the user's folders, where the rest of Ludonimbus is.
    ludonimbus_core::paths::use_host_folders();
    ludonimbus_core::headless::run(std::env::args().any(|a| a == "--once"), ludonimbus_core::headless::parent_arg(std::env::args().skip(1)));
}
