// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * What the user enters on Google's page, on a phone or another computer.
 */
export type GoogleDeviceCode = { userCode: string, 
/**
 * Where to enter it (google.com/device).
 */
verificationUrl: string, 
/**
 * Seconds the code is good for.
 */
expiresIn: number, };
