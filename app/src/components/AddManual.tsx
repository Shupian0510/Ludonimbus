// Adding games by hand (docs/ui-design.md, 「添加游戏」): it starts with
// what the user has. A PC game (「其他游戏」): its program or folder (an
// emulator's program goes on to the emulator's games; a game file — an
// .nsp, a disc image — is recognised and added as that game). An emulator
// game (「模拟器游戏」): pick the emulator (or its folder), then tick its
// games: the ones with saves first, then every other game it knows from its
// game folders (crates/core/src/emulibrary.rs). Only saves: find them.
import { useEffect, useMemo, useRef, useState } from "react";
import { AdapterInfo, api, EmulatorHere, type EmuTitle, errorText, Found, Overview, type Probe } from "../api";
import { bytes } from "../format";
import { msg, useT } from "../i18n";
import { sceneIs } from "../scene";
import { AddToSteam, type SteamCandidate } from "./AddToSteam";
import { Stat } from "./kit";
import { PlatformFolders } from "./PlatformFolders";
import { Place } from "./Platforms";
import { FinderGame, SaveFinder } from "./SaveFinder";
import { Badge, Button, Hint, Icon, PathField, Spinner, useUi } from "./ui";
import "../emulators.css";

const GENERIC_DIRS = ["bin", "bin64", "binaries", "win64", "win32", "x64", "x86", "game", "client"];

/** A name for a game from its exe: the closest folder that is not a generic one. */
function nameFromExe(exe: string): string {
  const parts = exe.split(/[\\/]/).slice(0, -1);
  for (let i = parts.length - 1; i >= 0; i--) {
    if (parts[i] && !GENERIC_DIRS.includes(parts[i].toLowerCase()) && !parts[i].endsWith(":")) return parts[i];
  }
  return exe.split(/[\\/]/).pop()!.replace(/\.exe$/i, "");
}

/** A program, on Linux too: an AppImage, a script, a file without an extension. */
const isProgram = (p: string) => /\.(exe|bat|cmd|lnk|appimage|sh|x86_64|x86)$/i.test(p) || (p.startsWith("/") && !/\.[^/]+$/.test(p));
/** The file a game's launch options start (`"D:\…\Game.nsp"`, `-b -e "…"`), by its name. */
const fileOf = (args: string) => args.match(/"([^"]+)"/)?.[1]?.split(/[\\/]/).pop() ?? null;
/** The game id at the end of an emulator game's scan id. */
const idOf = (f: Found) => f.id.split(":").pop() ?? "";

/**
 * Adding the game's program, its folder, or (for an emulator game) its game
 * file. `initial`: the picker to open at once (`file`: a program or game
 * file, `folder`: the game's folder); nothing picked there goes back.
 */
export function PcGame({
  onBack,
  onAdded,
  onEmulator,
  initial,
}: {
  onBack: () => void;
  onAdded: (key: string, name: string) => void;
  onEmulator: (exe: string, name: string) => void;
  initial?: "file" | "folder";
}) {
  const ui = useUi();
  const t = useT();
  const a = t.addGame;
  const [game, setGame] = useState<FinderGame | null>(null);
  const [rule, setRule] = useState<AdapterInfo | null>(null);
  const [name, setName] = useState("");
  const [file, setFile] = useState<Found | null>(null);
  // Browser preview (docs screenshots): a game file picked and recognised.
  useEffect(() => {
    if (sceneIs("add-game-file")) api.gameFile("D:\\Games\\Switch\\MHGU.nsp").then((f) => f && setFile(f), () => undefined);
  }, []);

  /** `install`: the game folder the user picked, when the program is inside it. */
  const chooseExe = async (exe: string, install?: string) => {
    const adapter = await api.detectAdapter(exe).catch(() => null);
    // An emulator: its games are added one by one.
    if (adapter?.emulator) return onEmulator(exe, adapter.name);
    setRule(adapter);
    setName(adapter?.name ?? nameFromExe(exe));
    setGame({ name: adapter?.name ?? nameFromExe(exe), exe, install: install ?? exe.replace(/[\\/][^\\/]*$/, "") });
  };

  const pick = async (): Promise<boolean> => {
    const p = await api.pickGameFile(game?.exe ?? null, true);
    if (!p) return false;
    if (isProgram(p)) {
      await chooseExe(p);
      return true;
    }
    // A game file: the emulator here that plays it, and which game it is.
    try {
      const f = await api.gameFile(p);
      if (f) setFile(f);
      else ui.toast(msg().addGame.fileUnknown(p.split(/[\\/]/).pop() ?? p), "warn");
      return !!f;
    } catch (e) {
      ui.toast(errorText(e), "bad");
      return false;
    }
  };

  const pickFolder = async (): Promise<boolean> => {
    const dir = await api.pickFolder(msg().addGame.pickGameFolder);
    if (!dir) return false;
    const exe = await api.exeInFolder(dir).catch(() => null);
    if (exe) {
      await chooseExe(exe, dir);
      return true;
    }
    setRule(null);
    setGame({ name: dir.split(/[\\/]/).filter(Boolean).pop() ?? "", exe: null, install: dir });
    return true;
  };

  // Came here from a button that picks: its picker at once, back when nothing was picked.
  const opened = useRef(false);
  useEffect(() => {
    if (!initial || opened.current || sceneIs("add-game-file")) return;
    opened.current = true;
    void (initial === "file" ? pick() : pickFolder()).then((ok) => !ok && onBack());
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [initial]);

  const add = async (n: string, saves: string[], title: string | null) => {
    const key = await api.addCustom(n, game?.exe ?? null, saves, title);
    ui.toast(msg().addGame.added(n));
    onAdded(key, n);
  };

  if (file) {
    return (
      <div className="form">
        <button className="link" onClick={() => setFile(null)}>
          {a.back}
        </button>
        <div className="found-card">
          <EmuTile e={{ name: file.emulator ?? file.name, logo: file.logo }} />
          <div className="add-info grow">
            <div className="row">
              <b>{file.name}</b>
              <code className="sample">{idOf(file)}</code>
            </div>
            <span className="add-facts">
              {file.emulator && <span className="stat">{file.emulator}</span>}
              {file.saveFiles > 0 && (
                <>
                  <Stat icon="file">{t.library.files(file.saveFiles)}</Stat>
                  <span className="stat">{bytes(file.saveBytes)}</span>
                </>
              )}
              {fileOf(file.args) && (
                <span className="stat" title={file.args}>
                  <Icon name="play" size={13} />
                  {fileOf(file.args)}
                </span>
              )}
            </span>
          </div>
          <Button
            kind="primary"
            icon="plus"
            onClick={async () => {
              try {
                const key = await api.addFound(file);
                ui.toast(msg().addGame.added(file.name));
                onAdded(key, file.name);
              } catch (e) {
                ui.toast(errorText(e), "bad");
              }
            }}
          >
            {t.saveFinder.add}
          </Button>
        </div>
      </div>
    );
  }
  if (!game) {
    return (
      <div className="form">
        <button className="link" onClick={onBack}>
          {a.back}
        </button>
        <div className="row">
          <Button kind="primary" icon="folder" onClick={pick}>
            {a.pickProgramOrFile}
          </Button>
          <Button icon="folder" onClick={pickFolder}>
            {a.pickGameFolder}
          </Button>
          <Hint text={a.pickProgramHint} />
        </div>
        <PlatformFolders onPick={chooseExe} />
      </div>
    );
  }
  if (rule) {
    return (
      <div className="form">
        <button className="link" onClick={() => setGame(null)}>
          {a.back}
        </button>
        <div className="banner banner-ok">
          <Icon name="check" /> {a.recognizedAs(rule.label)}
        </div>
        <label>
          <span>{t.saveFinder.name}</span>
          <input className="input" value={name} onChange={(e) => setName(e.target.value)} />
        </label>
        <div className="field">
          <span>{t.saveFinder.program}</span>
          <PathField path={game.exe} onPick={pick} />
        </div>
        <div className="row">
          <Button kind="primary" icon="plus" onClick={() => add(name.trim(), [], null).catch((e) => ui.toast(errorText(e), "bad"))} disabled={!name.trim()}>
            {t.saveFinder.add}
          </Button>
        </div>
      </div>
    );
  }
  // Keyed by the program so picking another one starts the search over.
  return <SaveFinder key={game.exe ?? ""} game={game} onBack={() => setGame(null)} onChangeExe={(exe) => void chooseExe(exe)} onDone={(c) => add(c.name, c.saves, c.ludusaviTitle)} />;
}

/** No program: find the saves, name the game. */
export function SavesOnly({ onBack, onAdded }: { onBack: () => void; onAdded: (key: string, name: string) => void }) {
  const ui = useUi();
  return (
    <SaveFinder
      game={{ name: "", exe: null, install: null }}
      onBack={onBack}
      onDone={async (c) => {
        const key = await api.addCustom(c.name, null, c.saves, c.ludusaviTitle);
        ui.toast(msg().addGame.added(c.name));
        onAdded(key, c.name);
      }}
    />
  );
}

/** An emulator's own icon on a neutral tile; its first letter when the program isn't here. */
function EmuTile({ e }: { e: { name: string; logo?: string | null } }) {
  const [failed, setFailed] = useState(false);
  return <span className="emu-tile">{e.logo && !failed ? <img src={e.logo} alt="" width={26} height={26} onError={() => setFailed(true)} /> : <b>{e.name.slice(0, 1)}</b>}</span>;
}

/**
 * 「添加游戏 → 模拟器游戏」. Step 1: the emulator (the ones here, with their
 * own icons; "浏览…" for a portable one). Step 2: its games with saves,
 * ticked to add; each may get its game file, and the ones with one can go
 * into Steam as they are added. Quietly beside: the whole emulator as one
 * entry.
 */
export function EmulatorGames({
  overview,
  startExe,
  notice,
  onBack,
  onAdded,
  onChanged,
}: {
  overview: Overview;
  startExe?: string;
  notice?: string;
  /** Back to where the emulator was picked from (none: this is the start). */
  onBack?: () => void;
  /** One game added: its setup. */
  onAdded: (key: string, name: string) => void;
  onChanged: (keys: string[]) => void | Promise<void>;
}) {
  const ui = useUi();
  const t = useT();
  const a = t.addGame;
  const [list, setList] = useState<EmulatorHere[] | null>(null);
  const [emu, setEmu] = useState<{ key: string; name: string; exe: string | null; logo: string | null } | null>(null);
  const [games, setGames] = useState<Found[] | null>(null);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [added, setAdded] = useState<Record<string, string>>({});
  const [alsoSteam, setAlsoSteam] = useState(true);
  const [toSteam, setToSteam] = useState<SteamCandidate[] | null>(null);
  /** The emulator whose program is known, and every game it knows. */
  const [probe, setProbe] = useState<Probe | null>(null);

  const probeAt = async (path: string, logos: EmulatorHere[] | null = list) => {
    setPicked(new Set());
    try {
      const p = await api.emulatorProbe(path);
      setProbe(p);
      setEmu({ key: p.adapter, name: p.name, exe: p.exe, logo: logos?.find((x) => x.key === p.adapter)?.logo ?? null });
    } catch (e) {
      ui.toast(errorText(e), "warn");
    }
  };

  useEffect(() => {
    api.emulatorsHere().then(
      (l) => {
        setList(l);
        // Came here with an emulator's program picked as a PC game.
        if (startExe) void probeAt(startExe, l);
      },
      () => setList([]),
    );
  }, [startExe]);

  useEffect(() => {
    // Without its program: the games with saves in its data folder.
    if (!emu || probe) return;
    setGames(null);
    setPicked(new Set());
    api.emulatorGames(emu.key, emu.exe).then(setGames, (e) => {
      ui.toast(errorText(e), "bad");
      setGames([]);
    });
  }, [emu?.key, emu?.exe]);

  /** In the library already: the same emulator and the same saves. */
  const inLibrary = useMemo(() => {
    const out = new Map<string, string>();
    for (const f of games ?? []) {
      const g = overview.games.find((x) => x.adapter === f.adapter && x.saves.join("|") === f.saves.join("|"));
      if (g) out.set(f.id, g.key);
    }
    return out;
  }, [games, overview.games]);

  const browse = async () => {
    const exe = await api.pickExe();
    if (exe) await probeAt(exe);
  };

  const browseFolder = async () => {
    const dir = await api.pickFolder(msg().addGame.emuFolderTitle);
    if (dir) await probeAt(dir);
  };

  const addProbed = async () => {
    if (!probe) return;
    const keys = [...picked];
    try {
      const r = await api.emulatorAdd(probe.exe, keys);
      setPicked(new Set());
      if (r.failed.length) ui.toast(r.failed.map(([n, why]) => `${n}: ${why}`).join("\n"), "bad");
      const first = probe.titles.find((x) => x.key === keys[0]);
      if (r.games.length === 1 && keys.length === 1) return onAdded(r.games[0], first?.name ?? "");
      if (!r.games.length) return;
      ui.toast(msg().addGame.addedMany(r.games.length));
      await onChanged(r.games);
      // Read again: which are in the library now. The ones with a game file can be started from Steam.
      const p = await api.emulatorProbe(probe.exe);
      setProbe(p);
      const startable = p.titles.filter((x) => keys.includes(x.key) && x.game && x.file && !x.via).map((x) => ({ key: x.game!, name: x.name }));
      if (alsoSteam && startable.length) setToSteam(startable);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const setFile = async (f: Found) => {
    if (!emu) return;
    const p = await api.pickGameFile(null, false);
    if (!p) return;
    try {
      const g = await api.gameFile(p, emu.key, emu.exe);
      if (!g) return ui.toast(msg().addGame.fileUnknown(p.split(/[\\/]/).pop() ?? p), "warn");
      if (idOf(g) !== idOf(f)) return ui.toast(msg().addGame.fileOther(g.name), "warn");
      setGames((all) => (all ?? []).map((x) => (x.id === f.id ? { ...x, args: g.args, exe: g.exe, install: g.install } : x)));
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const addPicked = async () => {
    const todo = (games ?? []).filter((f) => picked.has(f.id));
    const done: Record<string, string> = {};
    const failed: string[] = [];
    for (const f of todo) {
      try {
        done[f.id] = await api.addFound(f);
      } catch (e) {
        failed.push(`${f.name}: ${errorText(e)}`);
      }
    }
    const keys = Object.values(done);
    setAdded((x) => ({ ...x, ...done }));
    setPicked(new Set());
    if (failed.length) ui.toast(failed.join("\n"), "bad");
    if (keys.length === 1 && todo.length === 1) return onAdded(keys[0], todo[0].name);
    if (keys.length) {
      ui.toast(msg().addGame.addedMany(keys.length));
      await onChanged(keys);
      // The ones with a game file can be started from Steam: into Steam now, when asked.
      const startable = todo.filter((f) => done[f.id] && fileOf(f.args)).map((f) => ({ key: done[f.id], name: f.name }));
      if (alsoSteam && startable.length) setToSteam(startable);
    }
  };

  const addWhole = async () => {
    if (!emu?.exe) return;
    try {
      const key = await api.addCustom(emu.name, emu.exe, [], null);
      ui.toast(msg().addGame.added(emu.name));
      onAdded(key, emu.name);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  if (toSteam) {
    return (
      <div className="add-list">
        <button className="link" onClick={() => setToSteam(null)}>
          {t.saveFinder.backToList}
        </button>
        <h3>{t.addToSteam.add}</h3>
        <AddToSteam
          games={toSteam}
          onCancel={() => setToSteam(null)}
          onDone={(keys) => {
            setToSteam(null);
            void onChanged(keys);
          }}
        />
      </div>
    );
  }

  // Step 1: which emulator.
  if (!emu) {
    return (
      <div className="add-list">
        {onBack && (
          <button className="link" onClick={onBack}>
            {a.back}
          </button>
        )}
        <div className="row space">
          <h4>{a.emuPick}</h4>
          <span className="row">
            <Button small icon="folder" onClick={browseFolder}>
              {a.emuFolder}
            </Button>
            <Button small icon="search" onClick={browse}>
              {a.emuBrowse}
            </Button>
            <Hint text={a.emuFolderHint} />
          </span>
        </div>
        {!list ? (
          <div className="center pad">
            <Spinner />
          </div>
        ) : list.length === 0 ? (
          <p className="muted">{a.emuNone}</p>
        ) : (
          <div className="pick-list emu-list">
            {list.map((e) => (
              <button key={e.key} className="emu-row" onClick={() => (e.exe ? void probeAt(e.exe) : setEmu({ key: e.key, name: e.name, exe: e.exe, logo: e.logo ?? null }))}>
                <EmuTile e={e} />
                <span className="emu-text">
                  <b>{e.name}</b>
                  <span className="muted small">{e.platform}</span>
                </span>
                {e.games > 0 ? <Stat icon="file">{a.emuGames(e.games)}</Stat> : <span className="muted small">{a.emuNoSaves}</span>}
                {e.exe ? (
                  <code className="sample" title={e.exe}>
                    {e.exe.split(/[\\/]/).pop()}
                  </code>
                ) : (
                  <span className="muted small">{a.emuNoProgram}</span>
                )}
                <Icon name="chevron" size={16} />
              </button>
            ))}
          </div>
        )}
      </div>
    );
  }

  // Step 2, the program known: every game it knows, the ones with saves first.
  if (probe) {
    const free = probe.titles.filter((x) => !x.game && !x.ignored);
    const withSaves = probe.titles.filter((x) => x.hasSaves && !x.ignored);
    const others = probe.titles.filter((x) => !x.hasSaves && !x.ignored);
    const toggle = (key: string) => {
      const next = new Set(picked);
      if (!next.delete(key)) next.add(key);
      setPicked(next);
    };
    const row = (x: EmuTitle) => (
      <div key={x.key} className={`add-item compact${picked.has(x.key) ? " picked" : ""}`}>
        {!x.game && <input type="checkbox" checked={picked.has(x.key)} onChange={() => toggle(x.key)} aria-label={x.name} />}
        <div className="add-info">
          <div className="row">
            <b>{x.name}</b>
            <code className="sample">{x.id}</code>
            {x.game && <span className="member-tag">{x.via ? t.emulators.via(x.via) : a.groupAddedShort}</span>}
          </div>
          <span className="add-facts">
            {x.hasSaves ? <Stat icon="file">{t.emulators.hasSaves}</Stat> : <span className="muted small">{t.emulators.noSaves}</span>}
            {x.file && (
              <span className="stat" title={x.file}>
                <Icon name="play" size={13} />
                {x.file.split(/[\\/]/).pop()}
              </span>
            )}
          </span>
        </div>
      </div>
    );
    return (
      <div className="add-list">
        <button
          className="link"
          onClick={() => {
            setProbe(null);
            setEmu(null);
          }}
        >
          {a.emuOther}
        </button>
        {notice && (
          <div className="banner banner-info">
            <Icon name="check" />
            <span>{notice}</span>
          </div>
        )}
        <div className="emu-head">
          <EmuTile e={{ name: probe.name, logo: emu?.logo ?? null }} />
          <b>{probe.name}</b>
          {probe.platform && <span className="muted small">{probe.platform}</span>}
          {probe.portable && <Badge tone="info">{t.emulators.portable}</Badge>}
          <span className="grow" />
          {free.length > 1 && (
            <button className="link small" onClick={() => setPicked(picked.size === free.length ? new Set() : new Set(free.map((x) => x.key)))}>
              {picked.size === free.length ? a.selectNone : a.selectAll}
            </button>
          )}
        </div>
        <Place icon="drive" path={probe.exe} title={t.emulators.program} />
        {probe.data && <Place icon="archive" path={probe.data} title={t.emulators.data} />}
        {!probe.perGame ? (
          <p className="muted">{a.emuMemcards}</p>
        ) : probe.titles.length === 0 ? (
          <p className="muted">{a.emuNoGames}</p>
        ) : (
          <>
            {withSaves.length > 0 && <h4 className="emu-sec">{a.emuWithSaves}</h4>}
            {withSaves.map(row)}
            {others.length > 0 && (
              <h4 className="emu-sec">
                {a.emuOthers} <Hint text={a.emuOthersHint} />
              </h4>
            )}
            {others.map(row)}
          </>
        )}
        <div className="scan-foot emu-foot">
          <span className="emu-whole">
            <button className="link small" onClick={addWhole}>
              {a.emuWhole}
            </button>
            <Hint text={a.emuWholeHint} />
          </span>
          <span className="grow" />
          {picked.size > 1 && probe.titles.some((x) => picked.has(x.key) && x.file) && (
            <label className="check-line pf-also">
              <input type="checkbox" checked={alsoSteam} onChange={(e) => setAlsoSteam(e.target.checked)} />
              {a.alsoSteam}
              <Hint text={a.emuAlsoSteamHint} />
            </label>
          )}
          <Button kind="primary" icon="plus" onClick={addProbed} disabled={picked.size === 0} busyText={a.adding}>
            {a.addN(picked.size)}
          </Button>
        </div>
      </div>
    );
  }

  // Step 2, without its program: its games with saves.
  const rows = games ?? [];
  const free = rows.filter((f) => !inLibrary.has(f.id) && !added[f.id]);
  return (
    <div className="add-list">
      <button className="link" onClick={() => setEmu(null)}>
        {a.emuOther}
      </button>
      {notice && (
        <div className="banner banner-info">
          <Icon name="check" />
          <span>{notice}</span>
        </div>
      )}
      <div className="emu-head">
        <EmuTile e={emu} />
        <b>{emu.name}</b>
        {emu.exe && (
          <code className="sample" title={emu.exe}>
            {emu.exe}
          </code>
        )}
        <span className="grow" />
        {free.length > 1 && (
          <button className="link small" onClick={() => setPicked(picked.size === free.length ? new Set() : new Set(free.map((f) => f.id)))}>
            {picked.size === free.length ? a.selectNone : a.selectAll}
          </button>
        )}
      </div>
      {!games ? (
        <div className="center pad">
          <Spinner />
        </div>
      ) : rows.length === 0 ? (
        <p className="muted">{a.emuEmpty}</p>
      ) : (
        rows.map((f) => {
          const there = inLibrary.get(f.id) ?? added[f.id];
          const file = fileOf(f.args);
          return (
            <div key={f.id} className={`add-item compact${picked.has(f.id) ? " picked" : ""}`}>
              {!there && (
                <input
                  type="checkbox"
                  checked={picked.has(f.id)}
                  onChange={() => {
                    const next = new Set(picked);
                    if (!next.delete(f.id)) next.add(f.id);
                    setPicked(next);
                  }}
                />
              )}
              <div className="add-info">
                <div className="row">
                  <b>{f.name}</b>
                  <code className="sample">{idOf(f)}</code>
                  {there && <span className="member-tag">{a.groupAddedShort}</span>}
                </div>
                <span className="add-facts">
                  {f.saveFiles > 0 && (
                    <>
                      <Stat icon="file">{t.library.files(f.saveFiles)}</Stat>
                      <span className="stat">{bytes(f.saveBytes)}</span>
                    </>
                  )}
                  {file ? (
                    <span className="stat" title={f.args}>
                      <Icon name="play" size={13} />
                      {file}
                    </span>
                  ) : null}
                  {!there && emu.exe && (
                    <button className="link small" onClick={() => setFile(f)}>
                      {file ? a.fileChange : a.fileAdd}
                    </button>
                  )}
                  {!there && emu.exe && !file && <Hint text={a.fileHint} />}
                </span>
              </div>
            </div>
          );
        })
      )}
      <div className="scan-foot emu-foot">
        {emu.exe && (
          <span className="emu-whole">
            <button className="link small" onClick={addWhole}>
              {a.emuWhole}
            </button>
            <Hint text={a.emuWholeHint} />
          </span>
        )}
        <span className="grow" />
        {picked.size > 1 && rows.some((f) => picked.has(f.id) && fileOf(f.args)) && (
          <label className="check-line pf-also">
            <input type="checkbox" checked={alsoSteam} onChange={(e) => setAlsoSteam(e.target.checked)} />
            {a.alsoSteam}
            <Hint text={a.emuAlsoSteamHint} />
          </label>
        )}
        <Button kind="primary" icon="plus" onClick={addPicked} disabled={picked.size === 0} busyText={a.adding}>
          {a.addN(picked.size)}
        </Button>
      </div>
    </div>
  );
}
