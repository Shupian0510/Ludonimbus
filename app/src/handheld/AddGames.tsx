// Big screen: adding games with a controller (the desktop's 「添加游戏」):
// the games found on this device that aren't in the library (the quick scan,
// then Ludusavi's), ticked with A and added together with Y; the ones whose
// saves aren't known yet, which A finds (FindSaves.tsx); and the games Steam
// installed, backed up from then on (synced when Steam Cloud doesn't keep
// them), as on the desktop's platforms tab. X ticks everything. A folder to scan
// (an SD card, a games folder, one game's) or a game's program, and an
// emulator by its folder (a portable one too: every game it knows, with or
// without saves yet), all picked with the big screen's own file browser.
// Games just added go into Steam next, when the user wants: on Linux that is
// where a Windows game runs and has its saves.
import { useEffect, useMemo, useState } from "react";
import { api, errorText, type Found, type SteamCloudApp } from "../api";
import type { Probe } from "../bindings";
import { forgetScan, quickScan } from "../cloudImport";
import { groupOf, mergeFound, savesKnown, scanLudusaviOnce, steamable } from "../components/addScan";
import { usePlatforms } from "../components/Platforms";
import { Icon, Spinner, useUi } from "../components/ui";
import { msg, useT } from "../i18n";
import { Browse } from "./Browse";
import { FindSaves } from "./FindSaves";
import { addGamesToSteam } from "./gameActions";
import { type Button, focusFirst, Hints, useButtons } from "./nav";
import { useAsk } from "./Sheet";

const NONE: Set<string> = new Set();

/** The programs the browser lists beside the folders (Windows games run with Proton). */
const PROGRAMS = ["exe", "x86_64", "x86", "appimage"];

/** What a Steam game's row is ticked by. */
const steamId = (a: SteamCloudApp) => `steam:${a.appid}`;

/** A game worth offering: not added, installed, and not one Steam installed (those are listed from Steam itself). */
const offered = (f: Found) => {
  if (f.addedKey || f.notInstalled || f.storeGame || f.storeAppid != null) return false;
  const group = groupOf(f, NONE);
  return group === "ready" || group === "needs";
};

export function AddGames({
  onChanged,
  onDone,
  onBack,
  onSection,
}: {
  /** A game was added, more may follow. */
  onChanged: () => Promise<void>;
  onDone: () => Promise<void>;
  onBack: () => void;
  onSection: (d: number) => void;
}) {
  const t = useT();
  const h = t.handheld;
  const ui = useUi();
  const { ask, dialog } = useAsk();
  const [quick, setQuick] = useState<Found[] | null>(null);
  const [ludusavi, setLudusavi] = useState<Found[] | null>(null);
  /** The games Steam installed. */
  const [apps, setApps] = useState<SteamCloudApp[]>([]);
  /** Of those, the ones whose saves nothing knows (adding them said so). */
  const [appsUnknown, setAppsUnknown] = useState<Set<number>>(new Set());
  /** Found in folders the user scanned, or programs they picked. */
  const [folders, setFolders] = useState<Found[]>([]);
  /** Added while this page is open. */
  const [done, setDone] = useState<Set<string>>(new Set());
  const [finding, setFinding] = useState<Found | null>(null);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [adding, setAdding] = useState(false);
  const [browsing, setBrowsing] = useState<"scan" | "emulator" | null>(null);
  const [scanningFolder, setScanningFolder] = useState(false);
  /** An emulator picked by its folder: every game it knows. */
  const [probe, setProbe] = useState<Probe | null>(null);
  const platforms = usePlatforms();
  const where = (f: Found) => f.emulator ?? f.adapterName ?? platforms?.find((x) => x.key === f.platform)?.name ?? f.platform ?? t.addGame.source[f.source];
  useEffect(() => {
    quickScan().then(setQuick, (e) => {
      ui.toast(errorText(e), "bad");
      setQuick([]);
    });
    scanLudusaviOnce().then(setLudusavi, () => setLudusavi([]));
    api.steamCloudApps().then(setApps, () => undefined);
  }, []);
  /** The user's own folders' games first; the same game found twice once (a Steam shortcut keeps its shortcut). */
  const found = useMemo(() => {
    if (!quick) return null;
    const mine = new Set(folders.map((f) => f.exe));
    return mergeFound([quick, folders], ludusavi ?? [])
      .filter((f) => offered(f) && !done.has(f.id))
      .sort((a, b) => Number(mine.has(b.exe)) - Number(mine.has(a.exe)));
  }, [quick, folders, ludusavi, done]);
  const ready = (found ?? []).filter(savesKnown);
  const needs = (found ?? []).filter((f) => !savesKnown(f));
  const steam = apps.filter((a) => !a.key && !done.has(steamId(a)));
  const steamReady = steam.filter((a) => !appsUnknown.has(a.appid));
  const steamNeeds = steam.filter((a) => appsUnknown.has(a.appid));
  // A whole emulator's saves are picked on purpose, not with everything else.
  const tickable = [...ready.filter((f) => !f.wholeEmulator).map((f) => f.id), ...steamReady.map(steamId)];
  const allTicked = tickable.length > 0 && tickable.every((id) => picked.has(id));
  /** The first game the user pointed to: highlighted once it is found. */
  const first = [...ready, ...needs].find((f) => folders.some((x) => x.exe === f.exe))?.id;
  useEffect(() => {
    const id = requestAnimationFrame(focusFirst);
    return () => cancelAnimationFrame(id);
  }, [quick, folders, probe, finding]);
  const toggle = (id: string) =>
    setPicked((s) => {
      const n = new Set(s);
      if (n.has(id)) n.delete(id);
      else n.add(id);
      return n;
    });

  const add = async () => {
    if (adding || picked.size === 0) return;
    setAdding(true);
    let added = 0;
    let unknown = 0;
    if (probe) {
      try {
        const r = await api.emulatorAdd(probe.exe, [...picked]);
        if (r.failed.length) ui.toast(r.failed.map(([n, why]) => `${n}: ${why}`).join("\n"), "bad");
        added = r.games.length;
      } catch (e) {
        ui.toast(errorText(e), "bad");
      }
    } else {
      const pairs: Array<{ key: string; f: Found }> = [];
      for (const f of ready.filter((x) => picked.has(x.id))) {
        try {
          pairs.push({ key: await api.addFound(f), f });
          added++;
        } catch (e) {
          ui.toast(`${f.name}: ${errorText(e)}`, "bad");
        }
      }
      const r = await addSteam(steamReady.filter((a) => picked.has(steamId(a))));
      added += r.added;
      unknown = r.unknown;
      forgetScan();
      await offerSteam(pairs);
    }
    setAdding(false);
    if (added > 0) ui.toast(msg().handheld.added(added), "ok");
    if (unknown === 0) return onDone();
    // Their saves are still to be found: they wait on this page.
    ui.toast(msg().handheld.steamUnknown(unknown), "warn");
    setPicked(new Set());
    await onChanged();
  };

  /** Games Steam installed, all at once; the ones whose saves nothing knows stay for A to find. */
  const addSteam = async (list: SteamCloudApp[]): Promise<{ added: number; unknown: number }> => {
    if (list.length === 0) return { added: 0, unknown: 0 };
    try {
      const results = await api.steamCloudAdd(list.map((a) => a.appid));
      const failed = new Set(results.filter((r) => r.error).map((r) => r.appid));
      const unknown = results.filter((r) => r.savesUnknown).map((r) => r.appid);
      const other = results.find((r) => r.error && !r.savesUnknown);
      if (other?.error) ui.toast(other.error, "bad");
      setAppsUnknown((s) => new Set([...s, ...unknown]));
      setDone((s) => new Set([...s, ...list.filter((a) => !failed.has(a.appid)).map(steamId)]));
      return { added: list.length - failed.size, unknown: unknown.length };
    } catch (e) {
      ui.toast(errorText(e), "bad");
      return { added: 0, unknown: 0 };
    }
  };
  const findSteam = async (a: SteamCloudApp) => {
    try {
      const f = await api.steamCloudFound(a.appid);
      if (f) setFinding(f);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  /** Games just added that can go into Steam: asked once. */
  const offerSteam = async (pairs: Array<{ key: string; f: Found }>) => {
    const list = pairs.filter((p) => steamable(p.f));
    if (list.length === 0) return;
    try {
      if (!(await api.steamAccounts()).selected) return;
      const a = msg().addGame;
      const title = list.length === 1 ? a.notInSteamOne(list[0].f.name) : a.notInSteamMany(list.length);
      if (!(await ask({ title, text: a.notInSteamHint, confirm: msg().game.addSteam }))) return;
      const results = await addGamesToSteam(list.map((p) => p.key), ask);
      const bad = results?.find((r) => r.error);
      if (bad?.error) ui.toast(bad.error, "bad");
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  /** Games the user pointed to join the list: the ones that can be added ticked, one whose saves aren't known looked for at once. */
  const join = (more: Found[]) => {
    const known = [...(quick ?? []), ...folders];
    // A Steam shortcut of the same program stands for it, with the title the folder gave.
    const mine = more.map((f) => {
      const k = known.find((x) => x.id === f.id || (!!x.exe && x.exe === f.exe));
      return k ? { ...k, ludusaviTitle: k.ludusaviTitle ?? (savesKnown(k) ? null : f.ludusaviTitle) } : f;
    });
    const fresh = mine.filter(offered);
    setFolders((list) => [...mine.filter((f) => !list.some((x) => x.id === f.id)), ...list]);
    setPicked((s) => new Set([...s, ...fresh.filter(savesKnown).map((f) => f.id)]));
    const m = msg().handheld;
    if (fresh.length === 1 && !savesKnown(fresh[0])) return setFinding(fresh[0]);
    const unknown = fresh.filter((f) => !savesKnown(f)).length;
    if (fresh.length) ui.toast(m.scanned(fresh.length - unknown, unknown), "ok");
    else ui.toast(more.length ? m.scanAdded : m.scanNone, "warn");
  };
  const scanFolder = async (dir: string) => {
    setBrowsing(null);
    setScanningFolder(true);
    try {
      join(await api.scanFolder(dir));
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setScanningFolder(false);
    }
  };
  /** A program: an emulator's goes on to its games. */
  const pickProgram = async (exe: string) => {
    const adapter = await api.detectAdapter(exe).catch(() => null);
    if (adapter?.emulator) return pickEmulator(exe);
    setBrowsing(null);
    try {
      const f = await api.programFound(exe);
      join(f ? [f] : []);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const pickEmulator = async (dir: string) => {
    setBrowsing(null);
    try {
      const p = await api.emulatorProbe(dir);
      setPicked(new Set());
      setProbe(p);
    } catch (e) {
      ui.toast(errorText(e), "warn");
    }
  };

  useButtons({
    y: () => void add(),
    x: probe || tickable.length === 0 ? undefined : () => setPicked(allTicked ? new Set() : new Set(tickable)),
    b: () => {
      if (probe) {
        setProbe(null);
        setPicked(new Set());
      } else onBack();
    },
    // LB / RB: the other sections (not while a folder's games are listed: B goes back to the list first).
    lb: probe ? undefined : () => onSection(-1),
    rb: probe ? undefined : () => onSection(1),
  });

  const row = (f: Found, unknown: boolean) => (
    <button
      key={f.id}
      data-nav
      data-autofocus={f.id === first || undefined}
      className={`hh-list-row${picked.has(f.id) ? " on" : ""}`}
      onClick={() => (unknown ? setFinding(f) : toggle(f.id))}
      aria-pressed={unknown ? undefined : picked.has(f.id)}
    >
      {unknown ? <Icon name="search" size={20} /> : picked.has(f.id) ? "☑ " : "☐ "}
      {f.name}
      <span className="muted"> · {unknown ? (f.exe?.split(/[\\/]/).pop() ?? where(f)) : where(f)}</span>
    </button>
  );

  const steamRow = (a: SteamCloudApp) => {
    const id = steamId(a);
    const unknown = appsUnknown.has(a.appid);
    return (
      <button key={id} data-nav className={`hh-list-row${picked.has(id) ? " on" : ""}`} onClick={() => (unknown ? void findSteam(a) : toggle(id))} aria-pressed={unknown ? undefined : picked.has(id)}>
        {unknown ? <Icon name="search" size={20} /> : picked.has(id) ? "☑ " : "☐ "}
        {a.name}
        <span className="muted"> · Steam{unknown ? "" : ` · ${a.shown.cloudChoices ? t.steamUse.backup : t.steamUse.sync}`}</span>
      </button>
    );
  };

  if (finding) {
    return (
      <>
        <FindSaves
          key={finding.id}
          game={{ name: finding.name, exe: finding.exe, install: finding.install, args: finding.args }}
          onBack={() => setFinding(null)}
          onDone={async (c) => {
            const key = await api.addFound(finding, { name: c.name, saves: c.saves, ludusaviTitle: c.ludusaviTitle });
            forgetScan();
            ui.toast(msg().addGame.added(c.name), "ok");
            await offerSteam([{ key, f: { ...finding, name: c.name } }]);
            setDone((s) => new Set(s).add(finding.id));
            setFinding(null);
            // The last one: to the library. Others are ticked or wait for their saves.
            if (picked.size === 0 && needs.length + steamNeeds.length <= 1) await onDone();
            else await onChanged();
          }}
        />
        {dialog}
      </>
    );
  }

  const titles = probe ? probe.titles.filter((x) => !x.ignored).sort((a, b) => Number(b.hasSaves) - Number(a.hasSaves) || a.name.localeCompare(b.name)) : [];

  return (
    <>
      <main className="hh-main">
        {probe ? (
          <>
            <h2>{h.emuTitles(probe.name)}</h2>
            <p className="hh-path mono">{probe.install}</p>
            {!probe.perGame ? (
              <p className="muted">{t.addGame.emuMemcards}</p>
            ) : titles.length === 0 ? (
              <p className="muted">{h.emuNone}</p>
            ) : (
              <div className="hh-list">
                {titles.map((x) =>
                  x.game ? (
                    <div key={x.key} className="hh-file-row">
                      <span>{x.name}</span>
                      <span className="muted">{h.inLibrary}</span>
                    </div>
                  ) : (
                    <button key={x.key} data-nav className={`hh-list-row${picked.has(x.key) ? " on" : ""}`} onClick={() => toggle(x.key)} aria-pressed={picked.has(x.key)}>
                      {picked.has(x.key) ? "☑ " : "☐ "}
                      {x.name}
                      <span className="muted"> · {x.hasSaves ? t.emulators.hasSaves : t.emulators.noSaves}</span>
                    </button>
                  ),
                )}
              </div>
            )}
          </>
        ) : (
          <>
            <p className="muted hh-intro">{h.addIntro}</p>
            <div className="hh-row">
              <button data-nav onClick={() => setBrowsing("emulator")}>
                <Icon name="gamepad" size={20} /> {h.addEmulator}
              </button>
              <button data-nav onClick={() => setBrowsing("scan")} disabled={scanningFolder}>
                <Icon name="folder" size={20} /> {scanningFolder ? h.scanningFolder : h.scanFolder}
              </button>
            </div>
            {found === null ? (
              <div className="hh-center">
                <Spinner />
              </div>
            ) : (
              <div className="hh-add-lists">
                {found.length + steam.length === 0 && ludusavi && <p className="hh-center muted">{h.addNothing}</p>}
                {ready.length > 0 && <div className="hh-list">{ready.map((f) => row(f, false))}</div>}
                {steamReady.length > 0 && (
                  <section>
                    <h2>{h.steamInstalled(steamReady.length)}</h2>
                    <div className="hh-list">{steamReady.map(steamRow)}</div>
                  </section>
                )}
                {needs.length + steamNeeds.length > 0 && (
                  <section>
                    <h2>{t.addGame.groupNeeds(needs.length + steamNeeds.length)}</h2>
                    <div className="hh-list">
                      {steamNeeds.map(steamRow)}
                      {needs.map((f) => row(f, true))}
                    </div>
                  </section>
                )}
                {!ludusavi && (
                  <p className="muted hh-scanning">
                    <Spinner /> {t.addGame.scanning}
                  </p>
                )}
              </div>
            )}
          </>
        )}
      </main>
      <Hints
        items={[
          ["a", h.tick],
          ["y", adding ? h.adding : h.addPicked(picked.size)],
          ...(probe || tickable.length === 0 ? [] : [["x", allTicked ? h.tickNone : h.tickAll] as [Button, string]]),
          ["start", h.menu],
          ["b", h.back],
        ]}
      />
      {browsing && (
        <Browse
          title={browsing === "scan" ? h.scanFolderTitle : h.addEmulatorTitle}
          mode="folder"
          exts={PROGRAMS}
          onCancel={() => setBrowsing(null)}
          onPick={(p) => void (browsing === "scan" ? scanFolder(p) : pickEmulator(p))}
          onFile={(p) => void (browsing === "scan" ? pickProgram(p) : pickEmulator(p))}
        />
      )}
      {dialog}
    </>
  );
}
