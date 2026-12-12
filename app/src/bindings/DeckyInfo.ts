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
 * The plugin in Decky is that version or a later one, nothing to
 * install (see decky::up_to_date).
 */
current: boolean, 
/**
 * A terminal can be opened to install it (see decky::terminal).
 */
terminal: boolean, 
/**
 * Ludonimbus puts the plugin into Decky itself, no terminal or
 * password (DroidDeck, see decky::direct).
 */
direct: boolean, 
/**
 * Decky Loader runs and answers: it installs the plugin itself, no
 * terminal or password (see core::deckyapi).
 */
api: boolean, 
/**
 * Running in DroidDeck: Decky Loader comes from its More › Decky, and
 * a saved ZIP goes to Android's Download for its From ZIP.
 */
droiddeck: boolean, };
