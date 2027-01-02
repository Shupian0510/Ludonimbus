fn main() {
    // The sync records bring their own SQLite. WebKitGTK, which shows the
    // window, loads the system's: with ours in the list of what this program
    // offers to others, the system's calls would end up in it, and the two
    // are not the same version.
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "linux") {
        println!("cargo:rustc-link-arg-bins=-Wl,--exclude-libs,ALL");
    }
    tauri_build::build()
}
