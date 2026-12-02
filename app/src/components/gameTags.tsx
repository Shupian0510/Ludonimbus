// Small facts about a game on this PC that several screens show: where it
// comes from (its tag), whether its saves' place is known, whether it can go
// into Steam (docs/ui-design.md, section 4).
import { type GameView } from "../api";
import { type Category } from "../category";
import { detectedGroup, type SourceGroup } from "../source";
import { SourceTag } from "./Library";
import { PlatformLogo, usePlatforms } from "./Platforms";

/**
 * Where a game comes from, as a small tag under its name: the game platform
 * that installed it (its logo and name: Epic Games, Xbox…), else its source
 * (the emulator, recomps, PC game).
 */
export function GameTag({ game, group }: { game: GameView; group?: SourceGroup }) {
  const platforms = usePlatforms();
  const p = game.installedBy ? platforms?.find((x) => x.key === game.installedBy) : undefined;
  if (p) {
    return (
      <span className="src-tag">
        <PlatformLogo logo={p.logo} size={13} />
        {p.name}
      </span>
    );
  }
  return <SourceTag group={group ?? detectedGroup(game)} source={game.source} />;
}

/** A category as a tag: its logo and name (the library's list, the import list). */
export function CategoryTag({ category }: { category: Category }) {
  return (
    <span className="src-tag" title={category.detail ?? undefined}>
      <PlatformLogo logo={category.logo} size={13} />
      {category.label}
    </span>
  );
}

/** Where its saves are is known: a built-in rule, Ludusavi's database, or places chosen. */
export const savesKnown = (g: GameView) => !!g.store || g.saves.length > 0 || !!g.ludusaviTitle || !!g.adapter;

/** It can get a Steam shortcut: not in Steam yet, and its program is known and there. */
export const steamable = (g: GameView) => !g.store && !g.steam && g.health.state !== "noSteam" && !!g.exe && g.exeExists;
