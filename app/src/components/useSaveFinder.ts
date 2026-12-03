// Finding a game's saves, without the screen: the suggestions (its entry in
// Ludusavi's database, what its engine and Steam say, folders named like
// it), what is ticked, recording what changes while it is played. Shared by
// the desktop's save finder (SaveFinder.tsx) and the big screen's
// (handheld/FindSaves.tsx). Nothing is used until the user adds the game.
import { useEffect, useRef, useState } from "react";
import { api, errorText, SaveCandidate, SaveTitle } from "../api";
import { msg, useT } from "../i18n";
import { useUi } from "./ui";

export interface FinderGame {
  name: string;
  exe: string | null;
  install: string | null;
  args?: string;
}

export interface FinderChoice {
  name: string;
  saves: string[];
  ludusaviTitle: string | null;
}

const BIG = 200 * 1024 * 1024;

/** The last folder name of a path, to name a game after its save folder. */
const folderName = (p: string) => p.split(/[\\/]/).filter(Boolean).pop() ?? "";

/** A folder the user chose, shown as a ticked row. */
function chosen(path: string, reason: string): SaveCandidate {
  return { path, pattern: `${path}/**`, files: 0, bytes: 0, modified: null, sample: [], reason, likely: false };
}

export function useSaveFinder(game: FinderGame, onDone: (c: FinderChoice) => Promise<void>) {
  const ui = useUi();
  const t = useT();
  const f = t.saveFinder;
  const [name, setName] = useState(game.name);
  /** Ticked folders, by path: a suggestion, or `null` for one the user chose. */
  const [picked, setPicked] = useState<Map<string, SaveCandidate | null>>(new Map());
  const [suggestions, setSuggestions] = useState<SaveCandidate[] | null>(null);
  const [titles, setTitles] = useState<SaveTitle[] | null>(null);
  const [searched, setSearched] = useState<SaveTitle[]>([]);
  const [title, setTitle] = useState<string | null>(null);
  const [watching, setWatching] = useState(false);
  const [watched, setWatched] = useState<SaveCandidate[]>([]);

  // By value: callers build `game` anew on every render, and a search for the
  // same game shouldn't run again (nor an older one land after a newer one).
  useEffect(() => {
    let live = true;
    api.saveSuggest(game.name, game.exe, game.install).then(
      (s) => live && setSuggestions(s),
      () => live && setSuggestions([]),
    );
    if (game.name.trim() || game.exe)
      api.saveTitles(game.name, game.exe, game.install).then(
        (t) => live && setTitles(t),
        () => live && setTitles([]),
      );
    else setTitles([]);
    return () => void (live = false);
  }, [game.name, game.exe, game.install]);

  // The likely one is ticked once both lists are in, so finding the saves is
  // one click when Ludonimbus is sure: Ludusavi's entry with saves here, else
  // a likely folder with saves, else Ludusavi's entry found by name, else
  // where the game's engine says it will save (not played here yet). The
  // user can untick it; nothing is used before 「添加」.
  const autoPicked = useRef(false);
  useEffect(() => {
    if (autoPicked.current || !titles || !suggestions || title !== null || picked.size > 0) return;
    autoPicked.current = true;
    const withFiles = titles.find((x) => x.likely && x.files > 0);
    const folder = suggestions.find((c) => c.likely && c.files > 0);
    const byName = titles.find((x) => x.likely);
    const unplayed = suggestions.find((c) => c.likely);
    if (withFiles) setTitle(withFiles.title);
    else if (folder) setPicked(new Map([[folder.path, folder]]));
    else if (byName) setTitle(byName.title);
    else if (unplayed) setPicked(new Map([[unplayed.path, unplayed]]));
  }, [titles, suggestions, title, picked]);

  /** The game's entry in Ludusavi's database and folders exclude each other. */
  const pickTitle = (tt: string) => {
    const on = title !== tt;
    setTitle(on ? tt : null);
    if (on) {
      setPicked(new Map());
      if (!name.trim()) setName(tt);
    }
  };

  const toggle = (c: SaveCandidate) => {
    const next = new Map(picked);
    if (next.has(c.path)) next.delete(c.path);
    else next.set(c.path, c);
    setPicked(next);
    setTitle(null);
  };

  /** Titles of Ludusavi's database under another name. */
  const search = async (query: string) => {
    if (!query.trim()) return;
    try {
      const found = await api.ludusaviSearch(query);
      const known = new Set((titles ?? []).map((x) => x.title));
      setSearched(found.filter((x) => !known.has(x)).slice(0, 6).map((x) => ({ title: x, likely: false, reason: f.searched, files: 0 })));
      if (found.length === 0) ui.toast(f.noneFound, "warn");
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const startWatch = async () => {
    try {
      await api.saveWatchStart(game.exe, game.args ?? null, game.install);
      setWatching(true);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const stopWatch = async () => {
    try {
      const found = await api.saveWatchStop();
      setWatched(found);
      if (found.length === 0) ui.toast(msg().saveFinder.nothingChanged, "bad");
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setWatching(false);
    }
  };

  /** A folder the user chose, ticked. */
  const addFolder = (dir: string) => {
    setPicked(new Map(picked).set(dir, null));
    setTitle(null);
  };

  const submit = async () => {
    try {
      const saves = await Promise.all([...picked.entries()].map(([p, c]) => (c ? c.pattern : api.folderToPattern(p, game.exe))));
      const ludusaviTitle = saves.length ? null : title;
      // A name typed, or the database's title, or the save folder's.
      const first = [...picked.keys()][0];
      const fallback = ludusaviTitle ?? (first ? folderName(first) : "");
      await onDone({ name: name.trim() || fallback, saves, ludusaviTitle });
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const allTitles = [...(titles ?? []).filter((x) => x.likely), ...(titles ?? []).filter((x) => !x.likely).slice(0, 3), ...searched];
  const extra = [...watched, ...[...picked.entries()].filter(([, c]) => c === null).map(([p]) => chosen(p, f.chosen))];
  const loading = !suggestions || !titles;

  return {
    name,
    setName,
    title,
    pickTitle,
    picked,
    toggle,
    /** Ludusavi's titles: the likely ones, a few like them, the searched ones. */
    titles: allTitles,
    /** Folders that may hold the saves; `null` while they are looked for. */
    folders: suggestions && [...suggestions, ...extra],
    loading,
    nothing: !loading && allTitles.length === 0 && suggestions.length === 0 && extra.length === 0,
    big: [...picked.values()].some((c) => c && c.bytes > BIG),
    search,
    watching,
    startWatch,
    stopWatch,
    addFolder,
    /** Something is ticked: the game can be added. */
    ready: picked.size > 0 || !!title,
    submit,
  };
}
