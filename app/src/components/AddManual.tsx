// Adding a game by hand (docs/ui-design.md): it starts with what the user
// has. A PC game: its program or folder (an emulator's program goes on to
// the emulator's games; a game file — an .nsp, a disc image — is
// recognised and added as that game). An emulator game: pick the emulator,
// then tick its games that have saves, each optionally with its game file
// (so it can be started and added to Steam). Only saves: find them.
import { useEffect, useMemo, useState } from "react";
import { AdapterInfo, api, EmulatorHere, errorText, Found, Overview } from "../api";
import { bytes } from "../format";
import { msg, useT } from "../i18n";
import { sceneIs } from "../scene";
import { Stat } from "./kit";
import { PlatformFolders } from "./PlatformFolders";
import { FinderGame, SaveFinder } from "./SaveFinder";
import { Button, Hint, Icon, PathField, Spinner, useUi } from "./ui";

const GENERIC_DIRS = ["bin", "bin64", "binaries", "win64", "win32", "x64", "x86", "game", "client"];

/** A name for a game from its exe: the closest folder that is not a generic one. */
function nameFromExe(exe: string): string {
  const parts = exe.split(/[\\/]/).slice(0, -1);
  for (let i = parts.length - 1; i >= 0; i--) {
    if (parts[i] && !GENERIC_DIRS.includes(parts[i].toLowerCase()) && !parts[i].endsWith(":")) return parts[i];
  }
  return exe.split(/[\\/]/).pop()!.replace(/\.exe$/i, "");
}

const isProgram = (p: string) => /\.(exe|bat|cmd|lnk)$/i.test(p);
/** The file a game's launch options start (`"D:\…\Game.nsp"`, `-b -e "…"`), by its name. */
const fileOf = (args: string) => args.match(/"([^"]+)"/)?.[1]?.split(/[\\/]/).pop() ?? null;
/** The game id at the end of an emulator game's scan id. */
const idOf = (f: Found) => f.id.split(":").pop() ?? "";

type Mode = { name: "start" } | { name: "pc" } | { name: "emu"; exe?: string; notice?: string } | { name: "saves" };

export function Manual({ overview, onAdded, onChanged }: { overview: Overview; onAdded: (key: string) => void; onChanged: (keys: string[]) => void | Promise<void> }) {
  const t = useT();
  const a = t.addGame;
  // Browser preview (docs screenshots): the emulator's steps.
  const [mode, setMode] = useState<Mode>(() =>
    sceneIs("add-game-emulator")
      ? { name: "emu" }
      : sceneIs("add-game-emulator-games")
        ? { name: "emu", exe: "C:\\Users\\me\\Desktop\\Switch\\ryujinx\\Ryujinx.exe", notice: msg().addGame.emuNotice("Ryujinx") }
        : sceneIs("add-game-file")
          ? { name: "pc" }
          : { name: "start" },
  );
  const back = () => setMode({ name: "start" });

  if (mode.name === "pc") return <PcGame onBack={back} onAdded={onAdded} onEmulator={(exe, name) => setMode({ name: "emu", exe, notice: a.emuNotice(name) })} />;
  if (mode.name === "emu") return <EmulatorGames overview={overview} startExe={mode.exe} notice={mode.notice} onBack={back} onAdded={onAdded} onChanged={onChanged} />;
  if (mode.name === "saves") return <SavesOnly onBack={back} onAdded={onAdded} />;
  const choice = (icon: string, title: string, text: string, m: Mode) => (
    <button className="add-choice" onClick={() => setMode(m)}>
      <span className="add-choice-icon">
        <Icon name={icon} size={26} />
      </span>
      <b>{title}</b>
      <span className="muted small">{text}</span>
    </button>
  );
  return (
    <div className="add-choices">
      {choice("dev-desktop", a.choicePc, a.choicePcText, { name: "pc" })}
      {choice("play", a.choiceEmu, a.choiceEmuText, { name: "emu" })}
      {choice("file", a.choiceSaves, a.choiceSavesText, { name: "saves" })}
    </div>
  );
}

/** Adding the game's program, its folder, or (for an emulator game) its game file. */
function PcGame({ onBack, onAdded, onEmulator }: { onBack: () => void; onAdded: (key: string) => void; onEmulator: (exe: string, name: string) => void }) {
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

  const pick = async () => {
    const p = await api.pickGameFile(game?.exe ?? null, true);
    if (!p) return;
    if (isProgram(p)) return chooseExe(p);
    // A game file: the emulator here that plays it, and which game it is.
    try {
      const f = await api.gameFile(p);
      if (f) setFile(f);
      else ui.toast(msg().addGame.fileUnknown(p.split(/[\\/]/).pop() ?? p), "warn");
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const pickFolder = async () => {
    const dir = await api.pickFolder(msg().addGame.pickGameFolder);
    if (!dir) return;
    const exe = await api.exeInFolder(dir).catch(() => null);
    if (exe) return chooseExe(exe, dir);
    setRule(null);
    setGame({ name: dir.split(/[\\/]/).filter(Boolean).pop() ?? "", exe: null, install: dir });
  };

  const add = async (n: string, saves: string[], title: string | null) => {
    const key = await api.addCustom(n, game?.exe ?? null, saves, title);
    ui.toast(msg().addGame.added(n));
    onAdded(key);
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
                onAdded(key);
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
function SavesOnly({ onBack, onAdded }: { onBack: () => void; onAdded: (key: string) => void }) {
  const ui = useUi();
  return (
    <SaveFinder
      game={{ name: "", exe: null, install: null }}
      onBack={onBack}
      onDone={async (c) => {
        const key = await api.addCustom(c.name, null, c.saves, c.ludusaviTitle);
        ui.toast(msg().addGame.added(c.name));
        onAdded(key);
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
 * Step 1: the emulator (the ones here, with their own icons; "浏览…" for a
 * portable one). Step 2: its games with saves, ticked to add; each may get
 * its game file. Quietly beside: the whole emulator as one entry.
 */
function EmulatorGames({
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
  onBack: () => void;
  onAdded: (key: string) => void;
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

  useEffect(() => {
    api.emulatorsHere().then(
      (l) => {
        setList(l);
        // Came here with an emulator's program picked as a PC game.
        if (startExe) {
          api.detectAdapter(startExe).then((d) => {
            if (!d?.emulator) return;
            const here = l.find((x) => x.key === d.key);
            setEmu({ key: d.key, name: d.name, exe: startExe, logo: here?.logo ?? null });
          });
        }
      },
      () => setList([]),
    );
  }, [startExe]);

  useEffect(() => {
    if (!emu) return;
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
    if (!exe) return;
    const d = await api.detectAdapter(exe).catch(() => null);
    if (!d?.emulator) return ui.toast(msg().addGame.notEmulator, "warn");
    setEmu({ key: d.key, name: d.name, exe, logo: list?.find((x) => x.key === d.key)?.logo ?? null });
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
    if (keys.length === 1 && todo.length === 1) return onAdded(keys[0]);
    if (keys.length) {
      ui.toast(msg().addGame.addedMany(keys.length));
      await onChanged(keys);
    }
  };

  const addWhole = async () => {
    if (!emu?.exe) return;
    try {
      const key = await api.addCustom(emu.name, emu.exe, [], null);
      ui.toast(msg().addGame.added(emu.name));
      onAdded(key);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  // Step 1: which emulator.
  if (!emu) {
    return (
      <div className="add-list">
        <button className="link" onClick={onBack}>
          {a.back}
        </button>
        <div className="row space">
          <h4>{a.emuPick}</h4>
          <Button small icon="folder" onClick={browse}>
            {a.emuBrowse}
          </Button>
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
              <button key={e.key} className="emu-row" onClick={() => setEmu({ key: e.key, name: e.name, exe: e.exe, logo: e.logo ?? null })}>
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

  // Step 2: its games.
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
        <Button kind="primary" icon="plus" onClick={addPicked} disabled={picked.size === 0} busyText={a.adding}>
          {a.addN(picked.size)}
        </Button>
      </div>
    </div>
  );
}
