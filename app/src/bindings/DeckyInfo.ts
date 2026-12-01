// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

export type DeckyInfo = { 
/**
 * Decky Loader is installed.
 */
loader: boolean, 
/**
 * The version of Ludonimbus's plugin in Decky, if it is there.
 */
installed: string | null, 
/**
 * The version of the plugin this app carries.
 */
bundled: string, 
/**
 * A terminal can be opened to install it (see decky::terminal).
 */
terminal: boolean, 
/**
 * Running in DroidDeck: its own import of plugin ZIP files.
 */
droiddeck: boolean, };
