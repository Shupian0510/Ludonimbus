// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { NxInbox } from "./NxInbox";
import type { NxUser } from "./NxUser";

export type NxDevice = { id: string, name: string, pairedAt: string, lastSeen: string | null, 
/**
 * Its user accounts, as it last reported them (empty until a Switch
 * app of protocol 3 connects).
 */
users: Array<NxUser>, 
/**
 * It reaches the cloud itself while this PC is away (protocol 4).
 */
direct: boolean, 
/**
 * It has a Google Drive sign-in of its own.
 */
google: boolean, 
/**
 * When this PC last went through its inbox, and what came of it.
 */
inbox: NxInbox | null, 
/**
 * Backups in its inbox not taken in yet, as last looked.
 */
waiting: number, };
