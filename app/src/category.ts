// A game's category, as the library's 「平台」 filter and its groups show it
// (docs/ui-design.md, section 3): the game platform that installed it (its
// logo and name: Steam, Xbox, Epic…), else where it comes from (an emulator,
// recomps, PC games), in the three kinds 「添加游戏」 has.
import type { PlatformView } from "./api";
import { groupBySource, type SourceGroup, sourceRank, type Sourced } from "./source";

/** The three kinds of games, as 「添加游戏」 has them: a game platform's, an emulator's (or a console's), the others. */
export type Kind = "platform" | "emulator" | "other";
export const KINDS: Kind[] = ["platform", "emulator", "other"];

export interface Category {
  /** A game platform (`p:epic`), else a source group (`s:dolphin`, `s:pc games`). */
  id: string;
  label: string;
  logo: string | null;
  /** What the group runs on (`GameCube / Wii 模拟器`), when it says. */
  detail: string | null;
  /** Platforms first in their order, then emulators, consoles, recomps, PC games. */
  order: number;
  kind: Kind;
}

/** What a category needs to know of something shown: its source and, for a game on this PC, the platform that installed it. */
export interface Categorized extends Sourced {
  installedBy?: string | null;
}

const kindOfSource = (s: SourceGroup): Kind => (s.kind === "emulator" || s.kind === "console" ? "emulator" : s.kind === "xbox" ? "platform" : "other");

/**
 * Each item's category, by key. A source group with a platform's name (the
 * Xbox app's games added before `installedBy` was kept, a group the user
 * named "Steam") is that platform: never two categories with one name.
 */
export function categorize(items: Categorized[], platforms: PlatformView[] | null): Map<string, Category> {
  const at = new Map((platforms ?? []).map((p, i) => [p.key, { p, i }]));
  const named = new Map((platforms ?? []).map((p, i) => [p.name.trim().toLocaleLowerCase(), { p, i }]));
  const sources = groupBySource(items);
  const out = new Map<string, Category>();
  for (const item of items) {
    const group = sources.of.get(item.key)!;
    const e = (item.installedBy ? at.get(item.installedBy) : undefined) ?? named.get(group.id);
    out.set(
      item.key,
      e
        ? { id: `p:${e.p.key}`, label: e.p.name, logo: e.p.logo, detail: null, order: e.i, kind: "platform" }
        : { id: `s:${group.id}`, label: group.label, logo: group.logo, detail: group.detail, order: 100 + sourceRank(group), kind: kindOfSource(group) },
    );
  }
  return out;
}

/** The categories among `of`, each with how many items it has, in display order. */
export function categoryList(of: Map<string, Category>, lang: string): Array<Category & { n: number }> {
  const by = new Map<string, Category & { n: number }>();
  for (const c of of.values()) {
    const e = by.get(c.id);
    if (e) e.n++;
    else by.set(c.id, { ...c, n: 1 });
  }
  return [...by.values()].sort((x, y) => x.order - y.order || x.label.localeCompare(y.label, lang));
}
