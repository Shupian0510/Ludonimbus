// 「收藏夹」: ★收藏 and the user's own collections, like Steam's, the same on
// every device (docs/ui-design.md, section 3). Which games are in one is a
// tag on each game's card in the cloud (ludonimbus_core::shelf):
// `CollectionsDialog`, for one card or several. Whether one shows in the
// library and in Steam, and what it is called (ludonimbus_core::collections):
// `CollectionsMenu` in the library's bar and `CollectionsPanel` in the
// settings, both the same list; the big screen has its own
// (handheld/CollectionSheets.tsx) with the same `useCollections`.
import { useEffect, useMemo, useRef, useState } from "react";
import { api, type CollectionId, type CollectionsInSteam, type CollectionsView, type CollectionView, errorText, type Overview, type Shelf } from "../api";
import { currentLang, msg, useT } from "../i18n";
import { sceneIs } from "../scene";
import { useWindowVisible } from "../useWindowVisible";
import { Button, focusAnchor, Hint, Icon, IconButton, Modal, Toggle, useDropdown, useLayer, useUi } from "./ui";

// ---------------------------------------------------------------------------
// Names

/** A collection's tag, which is also its id. */
export const colTag = (name: string): `col:${string}` => `col:${name}`;

/** The longest names: a collection's (shelf.rs), the library's own in Steam (collections.rs). */
const NAME_MAX = 40;
const LIBRARY_NAME_MAX = 64;
/** What the library's own collection in Steam is called unless it was renamed. */
const LIBRARY_NAME = "Ludonimbus";

/** `raw` as a name of 1 to `max` characters without line breaks, trimmed; null when it isn't one. */
export const colName = (raw: string, max = NAME_MAX): string | null => {
  const n = raw.trim();
  return n.length >= 1 && [...n].length <= max && !/[\u0000-\u001f]/.test(n) ? n : null;
};

/** Names as Steam compares them: `RPG` and `rpg` are one there. */
const fold = (name: string) => name.trim().toLowerCase();

/** The user's collection called `name`, however it is written. */
export const colNamed = (view: CollectionsView, name: string): CollectionView | undefined => view.list.find((c) => fold(c.name) === fold(name));

/** Why the collection `id` (none: a new one) can't be called `raw`, in words; null when it can. The backend has the last word. */
export function nameProblem(view: CollectionsView, raw: string, id?: CollectionId): string | null {
  const c = msg().collections;
  const max = id === "library" ? LIBRARY_NAME_MAX : NAME_MAX;
  if (!colName(raw, max)) return c.nameLength(max);
  if (id !== "library" && [LIBRARY_NAME, view.library.name].some((n) => fold(n) === fold(raw))) return c.nameOwn;
  const there = colNamed(view, raw);
  return there && colTag(there.name) !== id ? c.taken : null;
}

/** The user's collections by name, in the order they are listed. */
export const byName = (list: CollectionView[]): CollectionView[] => {
  const lang = currentLang();
  return [...list].sort((a, b) => a.name.localeCompare(b.name, lang));
};

// ---------------------------------------------------------------------------
// Changing them

type Change = (o: Overview) => Overview;

/** What was changed here and the overview doesn't say yet, for every page that shows the collections (the cloud takes a moment). */
let changes: readonly Change[] = [];
const watchers = new Set<() => void>();
const setChanges = (next: readonly Change[]) => {
  changes = next;
  watchers.forEach((f) => f());
};
/**
 * They are state rather than a store of React's: a change goes in the same
 * render as the overview that says it. A store's updates come first, and for
 * a moment neither would say it (a switch flickers, a new row loses the
 * highlight).
 */
function useChanges(): readonly Change[] {
  const [mine, setMine] = useState(changes);
  useEffect(() => {
    const now = () => setMine(changes);
    now();
    watchers.add(now);
    return () => void watchers.delete(now);
  }, []);
  return mine;
}
/** One after the other, so that of two changes to the same one the last made counts. */
let queue: Promise<unknown> = Promise.resolve();

/** `o` with the collection `id` changed by `f`. */
const withOne = (o: Overview, id: CollectionId, f: (c: CollectionView) => CollectionView): Overview => {
  const v = o.collections;
  const next = id === "library" ? { library: f(v.library) } : id === "favorite" ? { favorite: f(v.favorite) } : { list: v.list.map((c) => (colTag(c.name) === id ? f(c) : c)) };
  return { ...o, collections: { ...v, ...next } };
};
const withNew = (o: Overview, name: string): Overview =>
  colNamed(o.collections, name) ? o : { ...o, collections: { ...o.collections, list: [...o.collections.list, { name, steam: true, hidden: false }] } };
const without = (o: Overview, id: CollectionId): Overview => ({ ...o, collections: { ...o.collections, list: o.collections.list.filter((c) => colTag(c.name) !== id) } });

/** `o` with the tags of its games' cards changed by `f`. */
const withTags = (o: Overview, f: (key: string, tags: string[]) => string[]): Overview => {
  const each = <T extends { key: string; shelves?: string[] }>(list: T[]): T[] =>
    list.map((v) => {
      const tags = v.shelves ?? [];
      const next = f(v.key, tags);
      return next === tags ? v : { ...v, shelves: next };
    });
  return { ...o, games: each(o.games), cloudOnly: each(o.cloudOnly) };
};
/** Every game in the collection `id` in `to` instead (null: in none). */
const retagged = (o: Overview, id: CollectionId, to: string | null): Overview =>
  withTags(o, (_, tags) => (tags.includes(id) ? [...tags.filter((x) => x !== id && x !== to), ...(to ? [to] : [])] : tags));

/** The collections and what can be done with them; each action says whether it worked (a Toast says why not). */
export interface Collections {
  view: CollectionsView;
  /** The whole overview, with the changes made here. */
  overview: Overview;
  show: (id: CollectionId, where: { steam?: boolean; library?: boolean }) => Promise<boolean>;
  create: (name: string) => Promise<boolean>;
  rename: (id: CollectionId, name: string) => Promise<boolean>;
  remove: (id: CollectionId) => Promise<boolean>;
  /** Games (every version, by key) into 「收藏」 or a collection, one that is made if need be; or out of it. */
  put: (keys: string[], tag: "favorite" | `col:${string}`, on: boolean) => Promise<boolean>;
}

/** The overview's collections, with changes made here shown at once, also in its games. `reload` reads the overview again. */
export function useCollections(given: Overview, reload: () => Promise<unknown>): Collections {
  const ui = useUi();
  const mine = useChanges();
  const overview = useMemo(() => mine.reduce((o, f) => f(o), given), [mine, given]);

  const run = async (change: Change, call: () => Promise<unknown>): Promise<boolean> => {
    setChanges([...changes, change]);
    const asked = queue.then(call);
    queue = asked.catch(() => undefined);
    try {
      await asked;
      await reload();
      return true;
    } catch (e) {
      ui.toast(errorText(e), "bad");
      return false;
    } finally {
      setChanges(changes.filter((x) => x !== change));
    }
  };

  return {
    view: overview.collections,
    overview,
    show: (id, where) =>
      run(
        (o) => withOne(o, id, (c) => ({ ...c, steam: where.steam ?? c.steam, hidden: where.library === undefined ? c.hidden : !where.library })),
        () => api.collectionShow(id, where),
      ),
    create: (name) =>
      run(
        (o) => withNew(o, name),
        () => api.collectionCreate(name),
      ),
    rename: (id, name) =>
      run(
        (o) => withOne(id.startsWith("col:") ? retagged(o, id, colTag(name)) : o, id, (c) => ({ ...c, name })),
        () => api.collectionRename(id, name),
      ),
    remove: (id) =>
      run(
        (o) => without(retagged(o, id, null), id),
        () => api.collectionDelete(id),
      ),
    put: (keys, tag, on) =>
      run(
        (o) => {
          const named = tag === "favorite" || !on ? o : withNew(o, tag.slice(4));
          return withTags(named, (key, tags) => (keys.includes(key) && tags.includes(tag) !== on ? (on ? [...tags, tag] : tags.filter((x) => x !== tag)) : tags));
        },
        () => api.setShelf(keys, tag, on),
      ),
  };
}

/** What is asked before a collection with games in it is deleted (`steam`: it goes from Steam too). */
export function deleteQuestion(name: string, steam: boolean): { title: string; text: string; confirm: string } {
  const c = msg().collections;
  return { title: c.removeTitle(name), text: steam ? c.removeTextSteam : c.removeText, confirm: c.remove };
}

/** Asks it, at the control just pressed. A collection without games goes at once. */
export function askDelete(ui: ReturnType<typeof useUi>, name: string, games: number, steam: boolean): Promise<boolean> {
  if (games === 0) return Promise.resolve(true);
  return ui.confirm({ ...deleteQuestion(name, steam), danger: true, anchor: focusAnchor() });
}

/** How the collections are in the Steam here, asked again every few seconds while `on` (Steam is opened or closed meanwhile, the plugin follows a switch). */
export function useCollectionsInSteam(on: boolean): CollectionsInSteam | null {
  const visible = useWindowVisible();
  const [state, setState] = useState<CollectionsInSteam | null>(null);
  useEffect(() => {
    if (!on || !visible) return;
    let live = true;
    const ask = () => api.collectionsInSteam().then((s) => live && setState(s), () => undefined);
    ask();
    const timer = window.setInterval(ask, 3000);
    return () => {
      live = false;
      window.clearInterval(timer);
    };
  }, [on, visible]);
  return state;
}

// ---------------------------------------------------------------------------
// The list: the library's menu, the settings

/** A collection's name being changed in its row: Enter or a click elsewhere keeps it, Escape leaves it as it was. */
function NameField({
  name,
  label,
  max,
  problem,
  onDone,
}: {
  name: string;
  label: string;
  max: number;
  problem: (raw: string) => string | null;
  /** `name`: the new one, null when it stays. `refocus`: the keyboard goes back to the row. */
  onDone: (name: string | null, refocus: boolean) => void;
}) {
  const [text, setText] = useState(name);
  const same = text.trim() === name;
  const bad = same || !text.trim() ? null : problem(text);
  const next = same || bad || !text.trim() ? null : text.trim();
  const ended = useRef(false);
  const end = (to: string | null, refocus: boolean) => {
    if (ended.current) return;
    ended.current = true;
    onDone(to, refocus);
  };
  // On top of the menu it is in: Escape is the field's first.
  useLayer(true, () => end(null, true));
  return (
    <span className="cl-field">
      <input
        className="input"
        value={text}
        maxLength={max}
        autoFocus
        aria-label={label}
        aria-invalid={!!bad}
        onFocus={(e) => e.currentTarget.select()}
        onChange={(e) => setText(e.target.value)}
        onBlur={() => end(next, false)}
        onKeyDown={(e) => {
          if (e.key !== "Enter" || e.nativeEvent.isComposing) return;
          e.preventDefault();
          if (same || next) end(next, true);
        }}
      />
      {bad && <span className="cl-bad">{bad}</span>}
    </span>
  );
}

/** The name of a new collection, and the button that makes it. `onCreate` says `false` when it didn't work: the name is there again. */
function NewCollection({ view, onCreate }: { view: CollectionsView; onCreate: (name: string) => Promise<boolean | void> }) {
  const t = useT();
  const c = t.collections;
  const [name, setName] = useState("");
  const bad = name.trim() ? nameProblem(view, name) : null;
  const create = async () => {
    const valid = colName(name);
    if (!valid || bad) return;
    setName("");
    if ((await onCreate(valid)) === false) setName((now) => now || valid);
  };
  return (
    <div className="col-new">
      <input
        className="input"
        value={name}
        maxLength={NAME_MAX}
        placeholder={c.newPlaceholder}
        onChange={(e) => setName(e.target.value)}
        onKeyDown={(e) => {
          if (e.key !== "Enter" || e.nativeEvent.isComposing) return;
          e.preventDefault();
          void create();
        }}
        aria-label={c.newPlaceholder}
        aria-invalid={!!bad}
      />
      <Button small icon="plus" disabled={!name.trim() || !!bad} onClick={create}>
        {c.create}
      </Button>
      {bad && <span className="cl-bad">{bad}</span>}
    </div>
  );
}

/**
 * Every collection in a row: its name (✎ changes it in place), how many
 * games, 🗑, and a switch each for 「游戏库」 and 「Steam」. First the one in
 * Steam that holds the whole library, then ★收藏, then the user's. Changes
 * apply at once.
 */
function CollectionList({
  cols,
  counts,
  cloud,
  steam,
  left,
  title,
  onPick,
}: {
  cols: Collections;
  /** How many of the library's games are in each, by id. */
  counts: ReadonlyMap<string, number>;
  /** A cloud is connected: without one, only the library's own in Steam is there. */
  cloud: boolean;
  /** Steam is on this device. */
  steam: boolean;
  /** The ones that are off and in Steam all the same, by name. */
  left: readonly string[];
  /** Beside the names of the columns. */
  title?: React.ReactNode;
  /** Show only this one's games in the library. */
  onPick?: (id: CollectionId) => void;
}) {
  const t = useT();
  const c = t.collections;
  const ui = useUi();
  const [renaming, setRenaming] = useState<CollectionId | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const list = useMemo(() => byName(cols.view.list), [cols.view.list]);

  const row = (id: CollectionId, one: CollectionView, { icon, name, hint }: { icon: string; name: string; hint?: string }) => {
    const n = counts.get(id) ?? 0;
    const mine = id.startsWith("col:");
    const renamed = (to: string | null, refocus: boolean) => {
      setRenaming(null);
      if (to) void cols.rename(id, to);
      // Back to the row's ✎, by then under its new name.
      const now = to && mine ? colTag(to) : id;
      if (refocus) requestAnimationFrame(() => box.current?.querySelector<HTMLElement>(`[data-id="${CSS.escape(now)}"] .icon-btn`)?.focus({ preventScroll: true }));
    };
    const remove = async () => {
      if ((await askDelete(ui, name, n, steam && one.steam)) && (await cols.remove(id))) ui.toast(msg().collections.removed(name), "ok");
    };
    return (
      <div key={id} className="cl-row" data-id={id}>
        <span className={`cl-mark${id === "favorite" ? " fav" : ""}`}>
          <Icon name={icon} size={15} />
        </span>
        {renaming === id ? (
          <NameField name={name} label={c.renameTitle(name)} max={id === "library" ? LIBRARY_NAME_MAX : NAME_MAX} problem={(raw) => nameProblem(cols.view, raw, id)} onDone={renamed} />
        ) : (
          <>
            <span className="cl-what">
              {onPick && id !== "library" ? (
                <button type="button" className="cl-name" onClick={() => onPick(id)} title={c.pick(name)}>
                  {name}
                </button>
              ) : (
                <span className="cl-name" title={name}>
                  {name}
                </span>
              )}
              {id === "library" ? <span className="cl-tag">{c.whole}</span> : <span className="chip-count">{n}</span>}
              {hint && <Hint text={hint} />}
              {id !== "favorite" && steam && !one.steam && left.includes(name) && <Hint text={c.leftHint} />}
            </span>
            <span className="cl-acts">
              {id !== "favorite" && <IconButton icon="edit" title={c.renameTitle(name)} onClick={() => setRenaming(id)} />}
              {mine && <IconButton icon="trash" title={c.remove} onClick={() => void remove()} />}
            </span>
          </>
        )}
        {cloud && <span className="cl-cell">{id !== "library" && <Toggle checked={!one.hidden} label={c.showInLibrary(name)} onChange={(v) => void cols.show(id, { library: v })} />}</span>}
        {steam && (
          <span className="cl-cell">
            <Toggle checked={one.steam} label={c.showInSteam(name)} onChange={(v) => void cols.show(id, { steam: v })} />
          </span>
        )}
      </div>
    );
  };

  return (
    <div ref={box} className="cl" data-cols={Number(cloud) + Number(steam)}>
      <div className="cl-row cl-head">
        <span className="cl-title">{title}</span>
        {cloud && <span className="cl-cell">{c.inLibrary}</span>}
        {steam && <span className="cl-cell">{c.inSteam}</span>}
      </div>
      <div className="cl-rows">
        {steam && row("library", cols.view.library, { icon: "library", name: cols.view.library.name, hint: c.wholeHint })}
        {cloud && row("favorite", cols.view.favorite, { icon: "star", name: t.library.favorites, hint: steam ? c.favoriteHint : undefined })}
        {cloud && list.map((x) => row(colTag(x.name), x, { icon: "bookmark", name: x.name }))}
      </div>
      {cloud ? <NewCollection view={cols.view} onCreate={cols.create} /> : <p className="cl-note muted small">{c.needCloud}</p>}
    </div>
  );
}

/** When changes get into the Steam here, unless that is at once; with what to do about it. */
function InSteamLine({ state, onPlugin }: { state: CollectionsInSteam | null; onPlugin: (decky: boolean) => void }) {
  const c = useT().collections;
  if (!state || state.when === "ready") return null;
  const todo = state.when === "update" ? c.toUpdate : state.when === "noPlugin" ? c.toInstall : null;
  return (
    <div className="cl-when">
      <Icon name={todo ? "info" : "clock"} size={14} />
      <span>{c.when[state.when]}</span>
      {todo && (
        <button type="button" className="link" onClick={() => onPlugin(state.decky)}>
          {todo}
        </button>
      )}
    </div>
  );
}

interface ListProps {
  overview: Overview;
  cols: Collections;
  /** How many of the library's games are in each, by id (Library.tsx `collectionCounts`). */
  counts: ReadonlyMap<string, number>;
  /** Open the settings of the Steam plugin: the one in Decky, or Millennium's. */
  onPlugin: (decky: boolean) => void;
}

/** 「收藏夹 ▾」 in the library's bar: which collections show in the bar and in Steam, their names, a new one. */
export function CollectionsMenu({ overview, cols, counts, onPick, onPlugin }: ListProps & { onPick: (id: CollectionId) => void }) {
  const c = useT().collections;
  const { open, setOpen, ref } = useDropdown();
  const cloud = overview.cloud.kind !== "none";
  const steam = overview.steamFound;
  const here = useCollectionsInSteam(open && steam);
  // Docs screenshots: the menu open.
  useEffect(() => {
    if (sceneIs("library-collections")) setOpen(true);
  }, [setOpen]);
  if (!cloud && !steam) return null;
  return (
    <div className="view-menu plat-filter" ref={ref}>
      <button type="button" className="sort-pill plat-pill" onClick={() => setOpen(!open)} aria-expanded={open} aria-haspopup="dialog" title={c.menuTitle}>
        <Icon name="bookmark" size={14} />
        <span>{c.menu}</span>
        <Icon name="down" size={13} />
      </button>
      {open && (
        <div className="popover cl-pop" role="dialog" aria-label={c.menu}>
          <CollectionList
            cols={cols}
            counts={counts}
            cloud={cloud}
            steam={steam}
            left={here?.left ?? []}
            title={
              <>
                {c.menu} <Hint text={steam ? c.menuHint : c.menuHintNoSteam} />
              </>
            }
            onPick={(id) => {
              setOpen(false);
              onPick(id);
            }}
          />
          {steam && <InSteamLine state={here} onPlugin={onPlugin} />}
        </div>
      )}
    </div>
  );
}

/** Settings → Steam → 「收藏夹」: the same list as the library's menu, on the page. */
export function CollectionsPanel({ overview, cols, counts, onPlugin }: ListProps) {
  const c = useT().collections;
  const cloud = overview.cloud.kind !== "none";
  const steam = overview.steamFound;
  const here = useCollectionsInSteam(steam);
  if (!cloud && !steam) return null;
  return (
    <section className="panel" id="settings-collections">
      <div className="panel-head">
        <Icon name="bookmark" />
        <h3>{c.menu}</h3>
        <Hint text={steam ? c.menuHint : c.menuHintNoSteam} />
      </div>
      {steam && <InSteamLine state={here} onPlugin={onPlugin} />}
      <CollectionList cols={cols} counts={counts} cloud={cloud} steam={steam} left={here?.left ?? []} />
    </section>
  );
}

// ---------------------------------------------------------------------------
// The games in them

/** Where the cards chosen stand on a shelf: all on it, some, none. */
type On = "all" | "some" | "none";

/**
 * 「收藏夹…」 for one card or several chosen ones: ★收藏 and the user's
 * collections, each a switch that applies at once on every device; a new one
 * by its name. Each change is done when made, so a click beside the dialog
 * closes it.
 */
export function CollectionsDialog({
  title,
  favorite,
  view,
  inside,
  onSet,
  onClose,
}: {
  title: string;
  /** Where the cards stand on 「收藏」. */
  favorite: On;
  /** Every collection there is, also the ones not shown in the library's bar. */
  view: CollectionsView;
  /** Where the cards stand in the collection of that name. */
  inside: (name: string) => On;
  /** Put the cards on the shelf, or take them off. */
  onSet: (tag: Shelf, on: boolean) => Promise<void>;
  onClose: () => void;
}) {
  const t = useT();
  const c = t.collections;

  const row = (label: string, on: On, tag: Shelf, icon: string) => (
    <label key={tag} className={`col-row${on === "some" ? " some" : ""}`}>
      <Icon name={icon} size={15} />
      <span className="col-name">{label}</span>
      {on === "some" && <span className="muted small">{c.some}</span>}
      <Toggle checked={on === "all"} onChange={(v) => void onSet(tag, v)} />
    </label>
  );

  return (
    <Modal title={title} onClose={onClose} dismiss="light">
      <div className="col-list">
        {row(t.library.favorites, favorite, "favorite", "star")}
        {byName(view.list).map((x) => row(x.name, inside(x.name), colTag(x.name), "bookmark"))}
      </div>
      <NewCollection view={view} onCreate={(name) => onSet(colTag(name), true)} />
      {view.list.length === 0 && <p className="muted small">{c.hint}</p>}
    </Modal>
  );
}
