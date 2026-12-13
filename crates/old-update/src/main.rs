//! The update that versions up to 1.1.1 get on ARM Linux. Everything it does,
//! and why, is in `ludonimbus_core::old_update`.

fn main() {
    #[cfg(target_os = "linux")]
    std::process::exit(ludonimbus_core::old_update::main());
    #[cfg(not(target_os = "linux"))]
    eprintln!("only for Linux");
}
