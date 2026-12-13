// Big screen: 「收藏夹」, over the library (its X sheet) and the settings
// (the Steam group): every collection and where it shows, each with a sheet
// of its own (its games, a switch each for the library and for Steam, its
// name, deleting it), and a new one. What the desktop's 「收藏夹 ▾」 does
// (components/Collections.tsx), for a controller.
import { useState } from "react";
import { type CollectionId, type CollectionsInSteam, type CollectionView } from "../api";
import { byName, type Collections, colTag, deleteQuestion, nameProblem, useCollectionsInSteam } from "../components/Collections";
import { Icon } from "../components/ui";
import { useT } from "../i18n";
import { Keyboard } from "./Keyboard";
import { useHighlightHere } from "./nav";
import { Sheet, type SheetItem, useAsk } from "./Sheet";

export function CollectionSheets({
  cols,
  counts,
  onPick,
  onClose,
}: {
  cols: Collections;
  /** How many of the library's games are in each, by id (Library.tsx `collectionCounts`). */
  counts: ReadonlyMap<string, number>;
  /** Show only this one's games in the library. */
  onPick?: (id: CollectionId) => void;
  onClose: () => void;
}) {
  const t = useT();
  const h = t.handheld;
  const c = t.collections;
  const { overview, view } = cols;
  const cloud = overview.cloud.kind !== "none";
  const steam = overview.steamFound;
  const here = useCollectionsInSteam(steam);
  const { ask, dialog } = useAsk();
  /** The one whose sheet is open, and the one to highlight in the list. */
  const [at, setAt] = useState<CollectionId | null>(null);
  const [last, setLast] = useState<CollectionId | null>(null);
  const [typing, setTyping] = useState<CollectionId | "new" | null>(null);
  useHighlightHere();

  const all: Array<{ id: CollectionId; name: string; icon: string; one: CollectionView }> = [
    ...(steam ? [{ id: "library" as const, name: view.library.name, icon: "library", one: view.library }] : []),
    ...(cloud ? [{ id: "favorite" as const, name: t.library.favorites, icon: "star", one: view.favorite }] : []),
    ...(cloud ? byName(view.list).map((one) => ({ id: colTag(one.name), name: one.name, icon: "bookmark", one })) : []),
  ];
  const open = all.find((x) => x.id === at);
  const games = (id: CollectionId) => counts.get(id) ?? 0;
  const go = (id: CollectionId | null) => {
    setLast(id ?? at);
    setAt(id);
  };

  if (typing) {
    const of = all.find((x) => x.id === typing);
    return (
      <Keyboard
        title={of ? c.renameTitle(of.name) : h.newCollection}
        value={of?.name ?? ""}
        problem={(v) => (v.trim() === of?.name ? null : nameProblem(view, v, of?.id))}
        onChange={() => undefined}
        onCancel={() => setTyping(null)}
        onDone={(v) => {
          const name = v.trim();
          setTyping(null);
          if (!name || name === of?.name) return;
          if (!of) {
            setLast(colTag(name));
            void cols.create(name);
          } else {
            if (of.id !== "library") setAt(colTag(name));
            void cols.rename(of.id, name);
          }
        }}
      />
    );
  }

  if (open) {
    const { id, name, one } = open;
    const remove = async () => {
      if (games(id) > 0 && !(await ask(deleteQuestion(name, steam && one.steam)))) return;
      go(null);
      void cols.remove(id);
    };
    const left = id !== "favorite" && !one.steam && !!here?.left.includes(name);
    const items: SheetItem[] = [];
    if (onPick && id !== "library") items.push({ label: h.collections.pick, sub: h.countGames(games(id)), icon: open.icon, onPress: () => onPick(id) });
    if (id !== "library") items.push({ label: h.collections.inLibrary, icon: "library", toggle: true, on: !one.hidden, onPress: () => void cols.show(id, { library: one.hidden }) });
    if (steam) items.push({ label: c.steam, icon: "steam", toggle: true, on: one.steam, onPress: () => void cols.show(id, { steam: !one.steam }) });
    if (id !== "favorite") items.push({ label: c.rename, icon: "edit", onPress: () => setTyping(id) });
    if (id.startsWith("col:")) items.push({ label: c.remove, icon: "trash", danger: true, gap: true, onPress: () => void remove() });
    return (
      <>
        <Sheet key={id} title={name} items={items} onClose={() => go(null)}>
          {steam && <p className="muted">{left ? c.leftHint : id === "library" ? c.wholeHint : id === "favorite" ? c.favoriteHint : h.collections.steamHint}</p>}
          <InSteamNote state={here} />
        </Sheet>
        {dialog}
      </>
    );
  }

  const places = (id: CollectionId, one: CollectionView) => {
    const inLibrary = id !== "library" && !one.hidden;
    const inSteam = steam && one.steam;
    const p = h.collections.places;
    return inLibrary && inSteam ? p.both : inLibrary ? p.library : inSteam ? p.steam : p.none;
  };
  return (
    <Sheet
      key="list"
      title={c.menu}
      onClose={onClose}
      items={[
        ...all.map((x) => ({
          label: x.name,
          sub: `${x.id === "library" ? c.whole : h.countGames(games(x.id))} · ${places(x.id, x.one)}`,
          icon: x.icon,
          first: x.id === last,
          onPress: () => go(x.id),
        })),
        ...(cloud ? [{ label: h.newCollection, icon: "plus", gap: true, onPress: () => setTyping("new") }] : []),
      ]}
    >
      {cloud ? <InSteamNote state={here} /> : <p className="muted">{c.needCloud}</p>}
    </Sheet>
  );
}

/** When a change gets into the Steam here, unless that is at once, and where the plugin it needs is. */
function InSteamNote({ state }: { state: CollectionsInSteam | null }) {
  const t = useT();
  if (!state || state.when === "ready") return null;
  const plugin = state.when === "update" || state.when === "noPlugin";
  const where = t.handheld.collections;
  return (
    <p className="hh-sheet-note">
      <Icon name={plugin ? "info" : "clock"} size={20} />
      <span>
        {t.collections.when[state.when]}
        {plugin && <small>{state.decky ? where.viaDecky : where.viaDesktop}</small>}
      </span>
    </p>
  );
}
