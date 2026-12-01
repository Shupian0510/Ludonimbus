//! The big screen's controllers on Linux, read by the app itself from evdev
//! (`/dev/input/event*`) next to the browser's own gamepads. WebKitGTK hands
//! the page a controller's buttons only through the mappings it knows: a
//! virtual pad whose mapping it doesn't get right (DroidDeck's, which its
//! own input layer provides) reached the page with its d-pad alone, and
//! every other button did nothing. Here every device that is a controller
//! is read, its Linux gamepad codes named the way the big screen names its
//! buttons, and each press and release goes to the window as a `pad` event
//! ([`Pad`]); the page adds them to the browser's gamepads, and takes them
//! only while its window has the focus (a game started from the big screen
//! has it then). Controllers plugged in later are found by looking again
//! every two seconds; what is found goes into `pads.log`. On Windows the
//! browser's gamepads (XInput) do the job, and nothing is read here.
// Elsewhere than Linux only the command is used; the reader's parts are Linux's (and the tests').
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use serde::Serialize;
use std::collections::{HashMap, HashSet};
use ts_rs::TS;

/// A controller button as the big screen names it: by its place on an Xbox
/// controller ("a" is the bottom face button, "x" the left one).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum PadButton {
    A,
    B,
    X,
    Y,
    Lb,
    Rb,
    Lt,
    Rt,
    Select,
    Start,
    Up,
    Down,
    Left,
    Right,
}

/// Whose button names a controller has (the glyphs the big screen draws).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum PadKind {
    Xbox,
    Playstation,
    Nintendo,
    Deck,
}

/// What a controller did: the `pad` event's payload. `dev` tells the
/// controllers apart (numbered as they are found), so one let go while
/// another holds the same button doesn't let it go.
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(untagged)]
pub enum Pad {
    /// A button or a direction pressed (`down`) or let go.
    Press { dev: u32, b: PadButton, down: bool, kind: PadKind },
    /// The right stick, from −1 (pushed up) to 1 (down), for scrolling; 0 at rest.
    Scroll { dev: u32, scroll: f32 },
}

// Linux's gamepad codes (linux/input-event-codes.h).
const BTN_SOUTH: u16 = 0x130;
const BTN_EAST: u16 = 0x131;
const BTN_NORTH: u16 = 0x133;
const BTN_WEST: u16 = 0x134;
const BTN_TL: u16 = 0x136;
const BTN_TR: u16 = 0x137;
const BTN_TL2: u16 = 0x138;
const BTN_TR2: u16 = 0x139;
const BTN_SELECT: u16 = 0x13a;
const BTN_START: u16 = 0x13b;
const BTN_DPAD_UP: u16 = 0x220;
const BTN_DPAD_DOWN: u16 = 0x221;
const BTN_DPAD_LEFT: u16 = 0x222;
const BTN_DPAD_RIGHT: u16 = 0x223;
const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const ABS_Z: u16 = 0x02;
const ABS_RY: u16 = 0x04;
const ABS_RZ: u16 = 0x05;
const ABS_HAT0X: u16 = 0x10;
const ABS_HAT0Y: u16 = 0x11;

/// Whose glyphs a controller gets, by its maker's USB id.
pub fn kind_of(vendor: u16) -> PadKind {
    match vendor {
        0x054c => PadKind::Playstation,
        0x057e => PadKind::Nintendo,
        0x28de => PadKind::Deck,
        _ => PadKind::Xbox,
    }
}

/// A gamepad code's button. Xbox-style drivers (xpad, Steam's virtual pads,
/// the Steam Deck) give the left and top face buttons the codes named after
/// their labels (X is `BTN_NORTH`'s code, Y `BTN_WEST`'s); PlayStation's and
/// Nintendo's go by where the buttons are (the top one is `BTN_NORTH`):
/// `positional` says which. The big screen's `x` is the left one and `y` the
/// top one either way.
pub fn button(code: u16, positional: bool) -> Option<PadButton> {
    use PadButton::*;
    Some(match code {
        BTN_SOUTH => A,
        BTN_EAST => B,
        BTN_NORTH if positional => Y,
        BTN_NORTH => X,
        BTN_WEST if positional => X,
        BTN_WEST => Y,
        BTN_TL => Lb,
        BTN_TR => Rb,
        BTN_TL2 => Lt,
        BTN_TR2 => Rt,
        BTN_SELECT => Select,
        BTN_START => Start,
        BTN_DPAD_UP => Up,
        BTN_DPAD_DOWN => Down,
        BTN_DPAD_LEFT => Left,
        BTN_DPAD_RIGHT => Right,
        _ => return None,
    })
}

/// One controller: what it holds down, and its sticks, hat and analog
/// triggers turned into presses and releases.
pub struct Controller {
    dev: u32,
    kind: PadKind,
    positional: bool,
    /// Each axis's range (minimum, maximum), by code.
    ranges: HashMap<u16, (i32, i32)>,
    /// `ABS_Z` / `ABS_RZ` as the triggers: on a pad whose right stick is
    /// `ABS_RX` / `ABS_RY`, when they rest at their minimum (on some older
    /// pads they are the right stick).
    triggers: HashSet<u16>,
    held: HashSet<PadButton>,
    scroll: f32,
}

impl Controller {
    pub fn new(dev: u32, vendor: u16, ranges: HashMap<u16, (i32, i32)>) -> Self {
        let kind = kind_of(vendor);
        let right_stick = ranges.contains_key(&ABS_RY);
        let triggers = [ABS_Z, ABS_RZ].into_iter().filter(|c| right_stick && ranges.get(c).is_some_and(|&(min, max)| min >= 0 && max > min)).collect();
        Controller { dev, kind, positional: matches!(kind, PadKind::Playstation | PadKind::Nintendo), ranges, triggers, held: HashSet::new(), scroll: 0.0 }
    }

    pub fn kind(&self) -> PadKind {
        self.kind
    }

    /// Press or let go of `b`, when that changes anything.
    fn set(&mut self, b: PadButton, down: bool, out: &mut Vec<Pad>) {
        let changed = if down { self.held.insert(b) } else { self.held.remove(&b) };
        if changed {
            out.push(Pad::Press { dev: self.dev, b, down, kind: self.kind });
        }
    }

    /// A key event: 1 presses, 0 lets go, 2 (a key's repeat) is nothing new.
    /// `None`: not a gamepad button.
    pub fn key(&mut self, code: u16, value: i32) -> Option<Vec<Pad>> {
        let b = button(code, self.positional)?;
        let mut out = Vec::new();
        match value {
            1 => self.set(b, true, &mut out),
            0 => self.set(b, false, &mut out),
            _ => {}
        }
        Some(out)
    }

    /// Where an axis is, from −1 to 1.
    fn norm(&self, code: u16, value: i32) -> f32 {
        let (min, max) = self.ranges.get(&code).copied().unwrap_or((-32768, 32767));
        if max <= min {
            return 0.0;
        }
        let half = (max - min) as f32 / 2.0;
        ((value as f32 - (min as f32 + half)) / half).clamp(-1.0, 1.0)
    }

    /// A direction pair on one axis: pressed past 0.6 of the way, let go back
    /// under 0.4, so a stick resting near the line doesn't flicker.
    fn stick(&mut self, neg: PadButton, pos: PadButton, n: f32, out: &mut Vec<Pad>) {
        for (b, along) in [(neg, -n), (pos, n)] {
            if self.held.contains(&b) {
                if along < 0.4 {
                    self.set(b, false, out);
                }
            } else if along > 0.6 {
                self.set(b, true, out);
            }
        }
    }

    /// An axis moved: the presses and releases it makes, or the right stick's scroll.
    pub fn axis(&mut self, code: u16, value: i32) -> Vec<Pad> {
        use PadButton::*;
        let mut out = Vec::new();
        match code {
            ABS_HAT0X => {
                self.set(Left, value < 0, &mut out);
                self.set(Right, value > 0, &mut out);
            }
            ABS_HAT0Y => {
                self.set(Up, value < 0, &mut out);
                self.set(Down, value > 0, &mut out);
            }
            ABS_X => {
                let n = self.norm(code, value);
                self.stick(Left, Right, n, &mut out);
            }
            ABS_Y => {
                let n = self.norm(code, value);
                self.stick(Up, Down, n, &mut out);
            }
            ABS_RY => {
                let n = self.norm(code, value);
                let scroll = if n.abs() > 0.2 { n } else { 0.0 };
                if (scroll - self.scroll).abs() > 0.05 || (scroll == 0.0 && self.scroll != 0.0) {
                    self.scroll = scroll;
                    out.push(Pad::Scroll { dev: self.dev, scroll });
                }
            }
            c if self.triggers.contains(&c) => {
                let (min, max) = self.ranges[&c];
                let at = (value - min) as f32 / (max - min) as f32;
                let b = if c == ABS_Z { Lt } else { Rt };
                if self.held.contains(&b) {
                    if at < 0.4 {
                        self.set(b, false, &mut out);
                    }
                } else if at > 0.6 {
                    self.set(b, true, &mut out);
                }
            }
            _ => {}
        }
        out
    }

    /// The controller went away: everything it held let go, its scroll stopped.
    pub fn release_all(&mut self) -> Vec<Pad> {
        let mut out = Vec::new();
        let mut held: Vec<PadButton> = self.held.iter().copied().collect();
        held.sort_by_key(|b| *b as u8);
        for b in held {
            self.set(b, false, &mut out);
        }
        if self.scroll != 0.0 {
            self.scroll = 0.0;
            out.push(Pad::Scroll { dev: self.dev, scroll: 0.0 });
        }
        out
    }
}

/// Words in the names of input devices that are never read as a controller,
/// even when they say "controller" (a DualSense's motion sensors, the
/// keyboard a Steam Deck's controller also is).
const NOT_A_PAD: &[&str] =
    &["keyboard", "mouse", "touchpad", "trackpad", "touchscreen", "motion sensors", "imu", "accelerometer", "consumer control", "system control"];
/// Words in the names of controllers, for one whose capabilities don't say it.
const PAD_NAMES: &[&str] = &["gamepad", "controller", "x-box", "xbox", "joystick", "joypad", " pad"];

/// What the reader sees of an input device, to tell a controller.
#[derive(Default)]
pub struct Looks<'a> {
    pub name: &'a str,
    /// It has the gamepad face buttons (`BTN_SOUTH` / `BTN_EAST`).
    pub face_buttons: bool,
    /// It has a keyboard's letter or Enter keys.
    pub keyboard_keys: bool,
    /// It has a hat (a d-pad as an axis).
    pub hat: bool,
    /// A mouse's movement, a touch surface, motion sensors.
    pub pointer_or_sensor: bool,
}

/// Whether to read a device as a controller: the gamepad face buttons, a
/// hat, or a controller's name, and nothing of a keyboard, a mouse, a touch
/// surface or motion sensors. (A keyboard is never read: its device isn't
/// kept open past this, and only gamepad codes are named anyway.)
pub fn is_pad(d: &Looks) -> bool {
    let name = d.name.to_lowercase();
    if d.pointer_or_sensor || NOT_A_PAD.iter().any(|w| name.contains(w)) || (d.keyboard_keys && !d.face_buttons) {
        return false;
    }
    d.face_buttons || d.hat || PAD_NAMES.iter().any(|w| name.contains(w)) || name.ends_with("pad")
}

/// Start reading controllers (once), for the big screen's page: whether
/// they are read here (Linux). The page calls it when it opens, so the
/// desktop view never opens an input device.
#[tauri::command]
pub fn pads_start(app: tauri::AppHandle) -> bool {
    #[cfg(target_os = "linux")]
    {
        static STARTED: std::sync::Once = std::sync::Once::new();
        STARTED.call_once(|| linux::start(app));
        true
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = app;
        false
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{is_pad, Controller, Looks};
    use evdev::{AbsoluteAxisType, Device, InputEventKind, Key, PropType, RelativeAxisType};
    use std::collections::{BTreeSet, HashMap, HashSet};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    use tauri::{AppHandle, Emitter};

    fn log(msg: String) {
        ludonimbus_core::logger::log("pads", msg);
    }

    fn looks(dev: &Device) -> bool {
        let keys = dev.supported_keys();
        let abs = dev.supported_absolute_axes();
        is_pad(&Looks {
            name: dev.name().unwrap_or(""),
            face_buttons: keys.is_some_and(|k| k.contains(Key::BTN_SOUTH) || k.contains(Key::BTN_EAST)),
            keyboard_keys: keys.is_some_and(|k| k.contains(Key::KEY_A) || k.contains(Key::KEY_ENTER)),
            hat: abs.is_some_and(|a| a.contains(AbsoluteAxisType::ABS_HAT0X)),
            pointer_or_sensor: dev.supported_relative_axes().is_some_and(|r| r.contains(RelativeAxisType::REL_X))
                || abs.is_some_and(|a| a.contains(AbsoluteAxisType::ABS_MT_POSITION_X))
                || dev.properties().contains(PropType::ACCELEROMETER),
        })
    }

    pub fn start(app: AppHandle) {
        log("looking for controllers".into());
        let open: Arc<Mutex<HashSet<PathBuf>>> = Arc::default();
        let next = Arc::new(AtomicU32::new(1));
        let _ = std::thread::Builder::new().name("pads".into()).spawn(move || {
            // Devices that aren't controllers, or that can't be opened: not
            // tried again until the list is cleared (every half minute, since
            // by then a number can be another device).
            let mut skip: HashSet<PathBuf> = HashSet::new();
            let mut cleared = Instant::now();
            let mut told: HashSet<String> = HashSet::new();
            loop {
                if cleared.elapsed() > Duration::from_secs(30) {
                    skip.clear();
                    cleared = Instant::now();
                }
                // The listing, and the first numbers by name too: a virtual
                // pad of an input layer that answers only opening it
                // (DroidDeck's) isn't in the listing.
                let mut paths: BTreeSet<PathBuf> = (0..32).map(|i| PathBuf::from(format!("/dev/input/event{i}"))).collect();
                if let Ok(dir) = std::fs::read_dir("/dev/input") {
                    paths.extend(dir.flatten().map(|e| e.path()).filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("event"))));
                }
                for path in paths {
                    if skip.contains(&path) || open.lock().map_or(true, |o| o.contains(&path)) {
                        continue;
                    }
                    match Device::open(&path) {
                        Ok(dev) if looks(&dev) => {
                            if let Ok(mut o) = open.lock() {
                                o.insert(path.clone());
                            }
                            let (app, open, n) = (app.clone(), open.clone(), next.fetch_add(1, Ordering::Relaxed));
                            let _ = std::thread::Builder::new().name("pad".into()).spawn(move || {
                                read(&app, n, &path, dev);
                                if let Ok(mut o) = open.lock() {
                                    o.remove(&path);
                                }
                            });
                        }
                        Ok(_) => {
                            skip.insert(path);
                        }
                        // Not there: tried again next time (a controller plugged in).
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                        Err(e) => {
                            // Said once per device and error (no permission, say).
                            if told.insert(format!("{}: {e}", path.display())) {
                                log(format!("could not open {}: {e}", path.display()));
                            }
                            skip.insert(path);
                        }
                    }
                }
                std::thread::sleep(Duration::from_secs(2));
            }
        });
    }

    /// Read one controller until it goes away (unplugged, switched off).
    fn read(app: &AppHandle, n: u32, path: &Path, mut dev: Device) {
        let name = dev.name().unwrap_or("a controller").to_string();
        let mut ranges = HashMap::new();
        if let (Some(axes), Ok(state)) = (dev.supported_absolute_axes(), dev.get_abs_state()) {
            for axis in axes.iter() {
                if let Some(info) = state.get(axis.0 as usize) {
                    ranges.insert(axis.0, (info.minimum, info.maximum));
                }
            }
        }
        let id = dev.input_id();
        let mut pad = Controller::new(n, id.vendor(), ranges);
        let axes: Vec<String> = dev.supported_absolute_axes().map(|a| a.iter().map(|x| format!("{x:?}")).collect()).unwrap_or_default();
        log(format!(
            "reading {name} ({:04x}:{:04x}, {}, {:?} glyphs): face buttons {}, axes [{}]",
            id.vendor(),
            id.product(),
            path.display(),
            pad.kind(),
            dev.supported_keys().is_some_and(|k| k.contains(Key::BTN_SOUTH)),
            axes.join(", ")
        ));
        // Codes that aren't gamepad buttons, said once each (a few at most).
        let mut unknown: HashSet<u16> = HashSet::new();
        loop {
            let mut out = Vec::new();
            match dev.fetch_events() {
                Ok(events) => {
                    for ev in events {
                        match ev.kind() {
                            InputEventKind::Key(_) => match pad.key(ev.code(), ev.value()) {
                                Some(p) => out.extend(p),
                                None => {
                                    if ev.value() == 1 && unknown.len() < 8 && unknown.insert(ev.code()) {
                                        log(format!("{name}: key {:#x} is not a gamepad button", ev.code()));
                                    }
                                }
                            },
                            InputEventKind::AbsAxis(_) => out.extend(pad.axis(ev.code(), ev.value())),
                            _ => {}
                        }
                    }
                }
                Err(e) => {
                    log(format!("{name} gone: {e}"));
                    for p in pad.release_all() {
                        let _ = app.emit("pad", p);
                    }
                    return;
                }
            }
            for p in out {
                let _ = app.emit("pad", p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PadButton::*;
    use super::*;

    fn press(b: PadButton, down: bool) -> Pad {
        Pad::Press { dev: 1, b, down, kind: PadKind::Xbox }
    }

    #[test]
    fn face_buttons_by_label_or_by_place() {
        // An Xbox-style pad (xpad, Steam's and DroidDeck's virtual pads): X is BTN_NORTH's code.
        assert_eq!(button(BTN_NORTH, false), Some(X));
        assert_eq!(button(BTN_WEST, false), Some(Y));
        // DualSense, Switch Pro: the top button is BTN_NORTH.
        assert_eq!(button(BTN_NORTH, true), Some(Y));
        assert_eq!(button(BTN_WEST, true), Some(X));
        assert_eq!(button(BTN_SOUTH, true), Some(A));
        assert_eq!(button(0x120, false), None, "a flight stick's trigger isn't a gamepad button");
        assert_eq!(kind_of(0x054c), PadKind::Playstation);
        assert_eq!(kind_of(0x28de), PadKind::Deck);
        assert_eq!(kind_of(0x045e), PadKind::Xbox);
    }

    #[test]
    fn keys_press_once_and_repeats_are_nothing() {
        let mut pad = Controller::new(1, 0x045e, HashMap::new());
        assert_eq!(pad.key(BTN_SOUTH, 1), Some(vec![press(A, true)]));
        assert_eq!(pad.key(BTN_SOUTH, 2), Some(vec![]));
        assert_eq!(pad.key(BTN_SOUTH, 1), Some(vec![]), "held already");
        assert_eq!(pad.key(BTN_SOUTH, 0), Some(vec![press(A, false)]));
        assert_eq!(pad.key(0x1e, 1), None, "a keyboard's A");
    }

    #[test]
    fn the_hat_and_the_stick_are_directions() {
        let mut pad = Controller::new(1, 0x045e, HashMap::from([(ABS_X, (-32768, 32767)), (ABS_Y, (-32768, 32767))]));
        assert_eq!(pad.axis(ABS_HAT0Y, 1), vec![press(Down, true)]);
        assert_eq!(pad.axis(ABS_HAT0Y, 0), vec![press(Down, false)]);
        // Past 0.6 presses, back under 0.4 lets go, in between nothing changes.
        assert!(pad.axis(ABS_X, -15000).is_empty());
        assert_eq!(pad.axis(ABS_X, -25000), vec![press(Left, true)]);
        assert!(pad.axis(ABS_X, -16000).is_empty());
        assert_eq!(pad.axis(ABS_X, -5000), vec![press(Left, false)]);
        // A stick of 0..255 (some pads), resting at 128.
        let mut small = Controller::new(1, 0x0079, HashMap::from([(ABS_Y, (0, 255))]));
        assert!(small.axis(ABS_Y, 128).is_empty());
        assert_eq!(small.axis(ABS_Y, 0), vec![press(Up, true)]);
    }

    #[test]
    fn triggers_only_where_the_right_stick_is_elsewhere() {
        let ranges = HashMap::from([(ABS_Z, (0, 255)), (ABS_RZ, (0, 255)), (ABS_RY, (-32768, 32767))]);
        let mut pad = Controller::new(1, 0x045e, ranges);
        assert_eq!(pad.axis(ABS_RZ, 250), vec![press(Rt, true)]);
        assert_eq!(pad.axis(ABS_RZ, 0), vec![press(Rt, false)]);
        // An older pad whose right stick is ABS_Z / ABS_RZ: no triggers.
        let mut old = Controller::new(1, 0x0079, HashMap::from([(ABS_Z, (0, 255)), (ABS_RZ, (0, 255))]));
        assert!(old.axis(ABS_RZ, 250).is_empty());
        // The right stick scrolls; back at rest, once, it says so.
        assert_eq!(pad.axis(ABS_RY, 32767), vec![Pad::Scroll { dev: 1, scroll: 1.0 }]);
        assert_eq!(pad.axis(ABS_RY, 0), vec![Pad::Scroll { dev: 1, scroll: 0.0 }]);
        assert!(pad.axis(ABS_RY, 100).is_empty());
    }

    #[test]
    fn gone_lets_go_of_everything() {
        let mut pad = Controller::new(1, 0x045e, HashMap::from([(ABS_RY, (-32768, 32767))]));
        pad.key(BTN_EAST, 1);
        pad.axis(ABS_HAT0X, 1);
        pad.axis(ABS_RY, 30000);
        let out = pad.release_all();
        assert_eq!(out.len(), 3);
        assert!(out.contains(&press(B, false)) && out.contains(&press(Right, false)));
        assert!(out.contains(&Pad::Scroll { dev: 1, scroll: 0.0 }));
        assert!(pad.release_all().is_empty());
    }

    #[test]
    fn which_devices_are_controllers() {
        let pad = |name, face_buttons, hat| Looks { name, face_buttons, hat, ..Default::default() };
        assert!(is_pad(&pad("Microsoft X-Box 360 pad 0", false, false)), "a virtual pad whose buttons its input layer doesn't list");
        assert!(is_pad(&pad("Sony Interactive Entertainment DualSense Wireless Controller", true, true)));
        assert!(is_pad(&pad("USB Gamepad", false, true)));
        assert!(!is_pad(&pad("Sony Interactive Entertainment DualSense Wireless Controller Motion Sensors", false, false)));
        assert!(!is_pad(&pad("Sony Interactive Entertainment DualSense Wireless Controller Touchpad", false, false)));
        assert!(!is_pad(&pad("SynPS/2 Synaptics TouchPad", false, false)));
        assert!(!is_pad(&Looks { name: "Valve Software Steam Deck Controller", keyboard_keys: true, ..Default::default() }), "the Deck's keyboard");
        assert!(!is_pad(&Looks { name: "Logitech G502", pointer_or_sensor: true, ..Default::default() }));
        assert!(!is_pad(&Looks { name: "AT Translated Set 2 keyboard", keyboard_keys: true, ..Default::default() }));
        let json = serde_json::to_value(press(Lb, true)).unwrap();
        assert_eq!(json, serde_json::json!({ "dev": 1, "b": "lb", "down": true, "kind": "xbox" }));
    }
}
