// Which games' saves the main window uploads by itself, and which it has
// tried already (App.tsx). Tests: ../test_auto_upload.mjs.
import type { GameView, StatusReport, UploadResult } from "./api";

type Checks = Record<string, StatusReport>;

/** How the saves of a game stood when it was last tried, by game. */
export type Tried = Record<string, string>;

const stand = (check?: StatusReport) => `${check?.status}:${check?.localHash ?? ""}`;

/**
 * The games with saves here that the cloud doesn't have. Each is tried once
 * per state of its saves, so one that can't go up (offline, a conflict)
 * isn't tried in a loop. Games that are running or with auto-sync off are
 * left alone.
 */
export function toUpload(games: GameView[], checks: Checks, checking: Record<string, boolean>, tried: Tried): GameView[] {
  return games.filter((g) => {
    const c = checks[g.key];
    if (!c || g.running || !g.autoSync || checking[g.key]) return false;
    if (c.status !== "localChanged" && c.status !== "notUploaded") return false;
    return tried[g.key] !== stand(c);
  });
}

/**
 * Upload `games` one at a time, noting each in `tried`. Not one that was
 * held back by something else than its saves: it was turned off since
 * ("leftAlone"), its settings kept changing while it synced ("keptChanging"),
 * or another cloud was connected, which ends it for the ones after it too
 * ("stopped"). On again, settled, or there, it is tried again.
 */
export async function uploadEach(games: GameView[], checks: Checks, tried: Tried, upload: (g: GameView, i: number) => Promise<UploadResult>): Promise<void> {
  for (const [i, g] of games.entries()) {
    tried[g.key] = stand(checks[g.key]);
    try {
      const result = await upload(g, i);
      if (result.kind === "done") continue;
      delete tried[g.key];
      if (result.kind === "stopped") break;
    } catch {
      /* stays as it is: the game's page says why */
    }
  }
}
