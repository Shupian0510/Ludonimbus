// Big screen: adding games with a controller (the desktop's 「添加游戏」):
// the quick scan's games that aren't in the library, ticked with A and added
// together with Y; a folder to scan (an SD card, a games folder) and an
// emulator by its folder (a portable one too: every game it knows, with or
// without saves yet), both picked with the big screen's own file browser.
// Finding a game's saves by hand stays in the desktop view.
import { useEffect, useState } from "react";
import { api, errorText, type Found } from "../api";
import type { Probe } from "../bindings";
import { forgetScan, quickScan } from "../cloudImport";
import { usePlatforms } from "../components/Platforms";
import { Icon, Spinner, useUi } from "../components/ui";
import { msg, useT } from "../i18n";
import { Browse } from "./Browse";
import { focusFirst, Hints, useButtons } from "./nav";

/** A game worth offering: not added, installed, its saves known or findable. */
const offered = (f: Found) => !f.addedKey && !f.registryOnly && !f.notInstalled && (f.saves.length > 0 || !!f.ludusaviTitle || !!f.adapter);

export function AddGames({ onDone, onBack, onSection }: { onDone: () => Promise<void>; onBack: () => void; onSection: (d: number) => void }) {
  const t = useT();
  const h = t.handheld;
  const ui = useUi();
  const [found, setFound] = useState<Found[] | null>(null);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [adding, setAdding] = useState(false);
  const [browsing, setBrowsing] = useState<"scan" | "emulator" | null>(null);
  const [scanningFolder, setScanningFolder] = useState(false);
  /** An emulator picked by its folder: every game it knows. */
  const [probe, setProbe] = useState<Probe | null>(null);
  const platforms = usePlatforms();
  const where = (f: Found) => f.emulator ?? f.adapterName ?? platforms?.find((x) => x.key === f.platform)?.name ?? f.platform ?? f.source;
  useEffect(() => {
    quickScan().then(
      (list) => setFound(list.filter(offered)),
      (e) => {
        ui.toast(errorText(e), "bad");
        setFound([]);
      },
    );
  }, []);
  useEffect(() => {
    const id = requestAnimationFrame(focusFirst);
    return () => cancelAnimationFrame(id);
  }, [found, probe]);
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
    if (probe) {
      try {
        const r = await api.emulatorAdd(probe.exe, [...picked]);
        if (r.failed.length) ui.toast(r.failed.map(([n, why]) => `${n}: ${why}`).join("\n"), "bad");
        added = r.games.length;
      } catch (e) {
        ui.toast(errorText(e), "bad");
      }
    } else {
      for (const f of (found ?? []).filter((x) => picked.has(x.id))) {
        try {
          await api.addFound(f);
          added++;
        } catch (e) {
          ui.toast(`${f.name}: ${errorText(e)}`, "bad");
        }
      }
      forgetScan();
    }
    setAdding(false);
    if (added > 0) ui.toast(msg().handheld.added(added), "ok");
    await onDone();
  };

  /** A folder's games join the list, ticked. */
  const scanFolder = async (dir: string) => {
    setBrowsing(null);
    setScanningFolder(true);
    try {
      const more = (await api.scanFolder(dir)).filter(offered);
      setFound((list) => {
        const known = new Set((list ?? []).map((f) => f.id));
        return [...more.filter((f) => !known.has(f.id)), ...(list ?? [])];
      });
      setPicked((s) => new Set([...s, ...more.map((f) => f.id)]));
      ui.toast(more.length ? msg().handheld.scanned(more.length) : msg().handheld.scanNone, more.length ? "ok" : "warn");
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setScanningFolder(false);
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
            ) : found.length === 0 ? (
              <p className="hh-center muted">{h.addNothing}</p>
            ) : (
              <div className="hh-list">
                {found.map((f) => (
                  <button key={f.id} data-nav className={`hh-list-row${picked.has(f.id) ? " on" : ""}`} onClick={() => toggle(f.id)} aria-pressed={picked.has(f.id)}>
                    {picked.has(f.id) ? "☑ " : "☐ "}
                    {f.name}
                    <span className="muted"> · {where(f)}</span>
                  </button>
                ))}
              </div>
            )}
          </>
        )}
      </main>
      <Hints
        items={[
          ["a", h.tick],
          ["y", adding ? h.adding : h.addPicked(picked.size)],
          ["start", h.menu],
          ["b", h.back],
        ]}
      />
      {browsing && (
        <Browse
          title={browsing === "scan" ? h.scanFolderTitle : h.addEmulatorTitle}
          mode="folder"
          onCancel={() => setBrowsing(null)}
          onPick={(p) => void (browsing === "scan" ? scanFolder(p) : pickEmulator(p))}
        />
      )}
    </>
  );
}
