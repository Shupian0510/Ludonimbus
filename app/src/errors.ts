// What a command that failed says, and what a window does about it. Kept
// apart from api.ts (only types imported) so `npm test` can run it.
import type { CommandError, ErrorCode } from "./bindings";

function commandError(e: unknown): CommandError | null {
  return typeof e === "object" && e !== null && typeof (e as CommandError).message === "string" ? (e as CommandError) : null;
}

/** An error in words: the backend's ({@link CommandError}), a thrown one, or whatever else failed. */
export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  const c = commandError(e);
  if (c) return c.message;
  return JSON.stringify(e);
}

/**
 * The code the backend sent with an error about Steam, if any. Never read
 * from its words: they may name a game or a folder called like a code.
 */
export function errorCode(e: unknown): ErrorCode | null {
  return commandError(e)?.code ?? null;
}

/**
 * Run a change that may need Steam closed: tried with Steam as it is, and
 * when the backend refuses because Steam runs (its STEAM_RUNNING code),
 * `ask` once and do it again with `closeSteam` (the backend closes and
 * reopens Steam). `null`: the user said no. Other errors are thrown as they are.
 */
export async function closingSteamIfAsked<T>(ask: () => Promise<boolean>, f: (closeSteam: boolean) => Promise<T>): Promise<T | null> {
  try {
    return await f(false);
  } catch (e) {
    if (errorCode(e) !== "STEAM_RUNNING") throw e;
    if (!(await ask())) return null;
    return await f(true);
  }
}
