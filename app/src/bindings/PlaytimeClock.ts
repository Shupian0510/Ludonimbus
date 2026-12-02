// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * One clock as the playtime panel shows it ([`detail`]).
 */
export type PlaytimeClock = { 
/**
 * What the user's corrections call it ([`clock_key`]).
 */
id: string, 
/**
 * Who counts: `steam`, `epic`, `xbox`, an emulator rule.
 */
source: string, 
/**
 * The platform's name.
 */
name: string, 
/**
 * The game on that platform: a Steam app id, a title id, an app name.
 */
title: string, 
/**
 * What that title is called, where the platform's files say it
 * ([`crate::playfix::name_titles`]).
 */
titleName: string | null, 
/**
 * The device a device's own clock is kept on (its name); `None`: kept
 * for an account (Steam, Epic, Xbox), the same on every device.
 */
device: string | null, secs: number, 
/**
 * The user said not to count it: not in the total.
 */
excluded: boolean, 
/**
 * The user counts it for the game (a title Ludonimbus didn't match).
 */
linked: boolean, };
