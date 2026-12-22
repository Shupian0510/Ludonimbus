// What can be done to a game's saves, defined once (docs/ui-design.md,
// section 4.5): the card's right-click menu, its "⋯", the game page and the
// sync center all run these, so a word means the same thing everywhere.
//
//   同步        upload what changed here; when another device has an update
//               and the saves here are just an older version, take it (what
//               is replaced is kept first and can be undone). Anything that
//               needs a choice opens the game's page instead.
//   备份        a named save that is kept for good.
//   不再管理    Ludonimbus forgets the game on this PC. The save files stay
//               on disk, the cloud keeps everything, the card turns grey.
import { useCallback } from "react";
import { withActivity } from "../activity";
import { api, errorText, seenOf, type GameView, type Outcome, type StatusReport } from "../api";
import { outcomeText } from "../format";
import { msg } from "../i18n";
import { removalCloudNote, removedToast } from "../steamCloudBack";
import { comesOf, notBackedUp, steamMayAsk } from "../syncRule";
import { withSteamClosed } from "./steamAction";
import { focusAnchor, type MenuItem, useUi } from "./ui";

/** Warnings that matter for writing the cloud's saves into `game`: with one, the user reads it on the game's page first. */
export function writeNotes(game: GameView, check: StatusReport): string[] {
  const t = msg();
  return [
    game.xboxContainers ? t.saves.xboxNote : "",
    check.tooNew ? t.saves.tooNew(check.tooNew) : "",
    steamMayAsk(game) ? t.steamCloud.restoreNote : "",
  ].filter(Boolean);
}

/**
 * The saves here are just an older version of what the cloud has (another
 * device played on), or are gone: taking the cloud's loses nothing, and
 * there is no warning to read first. One click is enough.
 */
export function plainlyOlder(game: GameView, check?: StatusReport): check is StatusReport {
  if (!check || game.running) return false;
  return (check.status === "cloudNewer" || check.status === "savesMissing" || check.status === "canRestore") && writeNotes(game, check).length === 0 && !!seenOf(check);
}

/** The game has saves here the cloud doesn't: they go up by themselves (App.tsx), nothing to decide. */
export function waitsToUpload(game: GameView, check?: StatusReport): boolean {
  if (game.running || notBackedUp(game)) return false;
  return check?.status === "localChanged" || check?.status === "notUploaded" || game.pending > 0;
}

/** What a card's one button does, if anything can be done with one click. */
export type CardAction = { kind: "sync" | "restore" | "compare"; label: string };

export function cardAction(game: GameView, check?: StatusReport): CardAction | null {
  const a = msg().hub.actions;
  // A Steam game set to 「不备份」: nothing to sync or restore with one click.
  if (!check || game.running || notBackedUp(game)) return null;
  if (check.status === "conflict" || game.conflict) return { kind: "compare", label: msg().library.openGame };
  if (check.status === "savesMissing" || check.status === "canRestore") return plainlyOlder(game, check) ? { kind: "restore", label: msg().savelib.addTitle } : { kind: "compare", label: msg().library.openGame };
  if (check.status === "cloudNewer" && comesOf(game, check) === "byHand") return plainlyOlder(game, check) ? { kind: "sync", label: a.sync } : { kind: "compare", label: msg().library.openGame };
  return null;
}

const toneOf = (o: Outcome) => (o.kind === "conflict" || o.kind === "changed" ? "warn" : o.kind === "offline" || o.kind === "queued" || o.kind === "skipped" || o.kind === "noCloud" ? "info" : "ok");

export function useSaveActions({
  onOpen,
  onChanged,
}: {
  /** Open the game's page: what an action falls back to when it needs a choice. */
  onOpen: (key: string) => void;
  /** After an action: load the library again and look at these games. */
  onChanged: (keys: string[]) => Promise<void>;
}) {
  const ui = useUi();

  /** 「同步」 on one game. */
  const sync = useCallback(
    async (game: GameView, check?: StatusReport) => {
      const t = msg();
      if (game.running) return;
      // Both changed, or a write that comes with a warning: the page shows the two sides.
      if (check && (check.status === "conflict" || game.conflict || ((check.status === "cloudNewer" || check.status === "savesMissing" || check.status === "canRestore") && !plainlyOlder(game, check)))) {
        onOpen(game.key);
        return;
      }
      const take = plainlyOlder(game, check);
      try {
        const o = await withActivity(take ? t.hub.activity.syncing : t.hub.activity.uploading, { detail: game.name, keys: [game.key] }, () =>
          take ? api.sync(game.key, "cloud", seenOf(check)) : api.sync(game.key),
        );
        ui.toast(outcomeText(o, game.name), toneOf(o));
      } catch (e) {
        ui.toast(errorText(e), "bad");
      }
      await onChanged([game.key]);
    },
    [ui, onOpen, onChanged],
  );

  /** 「备份」: a named save, kept for good. `count`: how many backups the game has, when that is known. */
  const backup = useCallback(
    async (game: GameView, count?: number) => {
      const g = msg().game;
      const fallback = count == null ? g.backup : g.backupDefault(count + 1);
      const typed = await ui.prompt({ title: g.backupTitle, text: g.backupText, placeholder: g.backupPlaceholder, value: fallback, confirm: g.backup });
      if (typed === null) return;
      const name = typed.trim() || fallback;
      try {
        const o = await withActivity(msg().hub.activity.backingUp, { detail: game.name, keys: [game.key] }, () => api.backup(game.key, name));
        ui.toast(o.kind === "uploaded" || o.kind === "upToDate" ? g.backedUp(name) : outcomeText(o, game.name), toneOf(o));
      } catch (e) {
        ui.toast(errorText(e), "bad");
      }
      await onChanged([game.key]);
    },
    [ui, onChanged],
  );

  const openSaves = useCallback(
    (game: GameView) => {
      api.openSaveFolder(game.key).catch((e) => ui.toast(errorText(e), "bad"));
    },
    [ui],
  );

  /** 「不再管理」: asked first, saying plainly that no save file is deleted. True when it was done. */
  const stopManaging = useCallback(
    async (game: GameView): Promise<boolean> => {
      const c = msg().game.config;
      // The Steam shortcut Ludonimbus made for it goes with it; one the user made stays.
      const created = !!game.steam?.created;
      // The control that asked, taken before anything waits.
      const anchor = focusAnchor();
      // Steam Cloud off for Ludonimbus's sake: on again, or how to (#344).
      const cloud = await removalCloudNote(game);
      const ok = await ui.confirm({
        title: c.removeTitle(game.name),
        text: c.removeText + cloud + (created ? c.removeSteamToo : ""),
        confirm: c.remove,
        anchor,
      });
      if (!ok) return false;
      try {
        if (created && (await withSteamClosed(ui, (close) => api.steamRemoveGame(game.key, close).then(() => true))) === null) return false;
        const done = removedToast(await api.removeGame(game.key));
        ui.toast(done.text, done.tone);
        await onChanged([]);
        return true;
      } catch (e) {
        ui.toast(errorText(e), "bad");
        return false;
      }
    },
    [ui, onChanged],
  );

  /** The rows of a game's menu: its one-click action first (in bold), then the rest. */
  const menu = useCallback(
    (game: GameView, check: StatusReport | undefined, opts: { cross?: () => void; page?: boolean; organize?: MenuItem[] } = {}): MenuItem[] => {
      const t = msg();
      const a = t.hub.actions;
      const one = cardAction(game, check);
      const running = game.running ? t.savelib.running : undefined;
      // A Steam game set to 「不备份」: no 同步 and no 备份 (Ludonimbus leaves it alone until its page's main button turns backing up on again).
      const idle = notBackedUp(game);
      const items: MenuItem[] = [];
      if (!opts.page) {
        if (one?.kind === "sync" || one?.kind === "restore") items.push({ label: one.label, icon: one.kind === "sync" ? "sync" : "download", primary: true, title: t.policy.takeTitle, onClick: () => sync(game, check) });
        else if (one?.kind === "compare") items.push({ label: a.compare, icon: "warn", primary: true, onClick: () => onOpen(game.key) });
        items.push({ label: a.open, icon: "arrow", primary: !one, onClick: () => onOpen(game.key) });
        if (!one && !idle) items.push({ label: a.sync, icon: "sync", disabled: game.running, title: running ?? a.syncTitle, onClick: () => sync(game, check) });
      }
      if (!idle) items.push({ label: a.backup, icon: "bookmark", disabled: game.running || check?.localFiles === 0, title: running, onClick: () => backup(game) });
      items.push({ label: a.openSaves, icon: "folder", onClick: () => openSaves(game) });
      if (opts.cross) items.push({ label: a.cross, icon: "transfer", onClick: opts.cross });
      // Where the card sits in the library (收藏, 置顶, 选择): its own group, before 不再管理.
      items.push(...(opts.organize ?? []));
      items.push({ label: a.stop, icon: "unlink", divider: true, onClick: () => void stopManaging(game) });
      return items;
    },
    [sync, backup, openSaves, stopManaging, onOpen],
  );

  return { sync, backup, openSaves, stopManaging, menu };
}
