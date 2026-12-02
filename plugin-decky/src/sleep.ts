// Steam is about to put the device to sleep: Steam asks its own page first,
// and this hears it there. Older Steam has it on `SteamClient.System`, newer
// Steam in a module of its page. Where neither is there (DroidDeck's session
// is stopped from outside) nothing is heard, and the saves were uploaded
// when Ludonimbus last looked.
import { findModuleChild } from "@decky/ui";

type Registered = (() => void) | { unregister?: () => void; Unregister?: () => void } | null | undefined;

/** The module of Steam's page that tells when the device is asked to sleep. */
function suspendModule(): any {
  return findModuleChild((m: any) => {
    if (!m || typeof m !== "object") return undefined;
    for (const name of Object.keys(m)) {
      try {
        if (typeof m[name]?.RegisterForNotifyRequestSuspend === "function") return m[name];
      } catch {
        /* not a module of ours */
      }
    }
    return undefined;
  });
}

/** Calls `fn` whenever the device is about to sleep, until the function returned is called. */
export function beforeSleep(fn: () => void): () => void {
  let on: Registered = null;
  try {
    on = (SteamClient as any)?.System?.RegisterForOnSuspendRequest?.(fn);
    // Steam's services are answered: 1 is "OK".
    on ??= suspendModule()?.RegisterForNotifyRequestSuspend?.(() => {
      fn();
      return 1;
    });
  } catch {
    /* this Steam doesn't say */
  }
  return () => {
    try {
      if (typeof on === "function") on();
      else (on?.unregister ?? on?.Unregister)?.call(on);
    } catch {
      /* Steam's page is going */
    }
  };
}
