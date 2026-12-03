// What a game's options do on the big screen (its page's X sheet and its
// settings page): the same calls as the desktop's card menu and game page,
// with the big screen's own questions.
import { api, errorText, type GameView, type Overview, type Shelf } from "../api";
import { cardsOf, type Card } from "../components/Library";
import { familyOf, variantLabel } from "../components/SaveLibrary";
import { useUi } from "../components/ui";
import { msg } from "../i18n";
import { withSteamClosedAsk, type Question } from "./Sheet";

/** The library card a game is on (its versions share one), and the collections there are. */
export function cardOf(overview: Overview, key: string): { card: Card | null; collections: string[] } {
  const all = cardsOf(overview);
  return { card: all.find((c) => c.members.some((m) => m.key === key)) ?? null, collections: [...new Set(all.flatMap((c) => c.collections))].sort() };
}

/** The version's name when the game has several ("Ryujinx"), else null. */
export function versionName(overview: Overview, key: string): string | null {
  const members = familyOf(overview, key);
  const me = members.find((m) => m.key === key);
  return members.length > 1 && me ? variantLabel(me) : null;
}

/**
 * Games into Steam under the account in use, with artwork when there is a
 * SteamGridDB key. `null`: no Steam here, or the user said no to closing it.
 */
export async function addGamesToSteam(keys: string[], ask: (q: Question) => Promise<boolean>) {
  const accounts = await api.steamAccounts();
  const account = accounts.selected;
  if (!account) return null;
  const art = await api.sgdbStatus().then(
    (s) => s.hasKey,
    () => false,
  );
  return withSteamClosedAsk(ask, (close) => api.steamAddGames(keys, account, art, close));
}

export function useGameActions({
  overview,
  gameKey,
  ask,
  onChanged,
  onRemoved,
}: {
  overview: Overview;
  gameKey: string;
  ask: (q: Question) => Promise<boolean>;
  onChanged: () => Promise<void>;
  onRemoved?: () => Promise<void>;
}) {
  const ui = useUi();
  const game: GameView | undefined = overview.games.find((g) => g.key === gameKey);
  const { card } = cardOf(overview, gameKey);
  const keys = card ? card.members.map((m) => m.key) : [gameKey];

  const run = async (f: () => Promise<void>) => {
    try {
      await f();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  /** 收藏, or a collection (`col:<name>`): every version of the game, as the library's cards do. */
  const shelve = (tag: Shelf, on: boolean) =>
    run(async () => {
      await api.setShelf(keys, tag, on);
      ui.toast(tag === "favorite" ? msg().library.favDone(1, on) : msg().collections.done(tag.slice(4), 1, on), "ok");
      await onChanged();
    });

  /** A named save, kept for good (the desktop's 「备份」). */
  const backup = (name: string) =>
    run(async () => {
      if (!game) return;
      const g = msg().game;
      const o = await api.backup(game.key, name);
      ui.toast(o.kind === "uploaded" || o.kind === "upToDate" ? g.backedUp(name) : msg().handheld.backupNot, o.kind === "uploaded" || o.kind === "upToDate" ? "ok" : "info");
      await onChanged();
    });

  /** The save line's online auto-sync (sync/auto.rs): every device on it at once. */
  const toggleAuto = () =>
    run(async () => {
      if (!game) return;
      await api.setAutoSync(game.key, !game.auto.on);
      ui.toast(game.auto.on ? msg().savelib.autoPullOff : msg().savelib.autoPullOn, "ok");
      await onChanged();
    });

  /** This version into Steam: its shortcut starts it through Ludonimbus, which syncs it. */
  const addSteam = () =>
    run(async () => {
      if (!game) return;
      if (!(await api.steamAccounts()).selected) {
        ui.toast(msg().handheld.steamNone, "bad");
        return;
      }
      const results = await addGamesToSteam([game.key], ask);
      if (!results) return;
      const bad = results.find((r) => r.error);
      ui.toast(bad?.error ?? msg().addToSteam.addedOne(game.name), bad ? "bad" : "ok");
      await onChanged();
    });

  /** Steam auto-sync on or off: the shortcut goes through Ludonimbus, or back to how it was. */
  const toggleSteam = () =>
    run(async () => {
      if (!game?.steam) return;
      const on = !game.steam.enabled;
      if ((await withSteamClosedAsk(ask, (close) => api.steamSetEnabled(game.key, on, close).then(() => true))) === null) return;
      ui.toast(on ? msg().game.steamOn : msg().game.steamOff, "ok");
      await onChanged();
    });

  /** The shortcut Ludonimbus made, out of Steam (easy to add again). */
  const removeSteam = () =>
    run(async () => {
      if (!game) return;
      const g = msg().game;
      if (!(await ask({ title: g.removeSteamTitle, text: g.removeSteamText, confirm: msg().steamPlugin.remove }))) return;
      if ((await withSteamClosedAsk(ask, (close) => api.steamRemoveGame(game.key, close).then(() => true))) === null) return;
      ui.toast(g.removedSteam, "ok");
      await onChanged();
    });

  /** 不再管理: out of the library; no save file is deleted, here or in the cloud. */
  const stopManaging = () =>
    run(async () => {
      if (!game) return;
      const c = msg().game.config;
      const created = !!game.steam?.created;
      if (!(await ask({ title: c.removeTitle(game.name), text: c.removeText + (created ? c.removeSteamToo : ""), confirm: c.remove }))) return;
      if (created && (await withSteamClosedAsk(ask, (close) => api.steamRemoveGame(game.key, close).then(() => true))) === null) return;
      await api.removeGame(game.key);
      ui.toast(c.removed, "ok");
      await (onRemoved ?? onChanged)();
    });

  return { game, card, shelve, backup, toggleAuto, addSteam, toggleSteam, removeSteam, stopManaging };
}
