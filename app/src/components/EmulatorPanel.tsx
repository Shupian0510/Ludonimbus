// 「管理」 an emulator from its group in the library: its program, where it
// keeps saves, the folders its games are in, which of its games Ludonimbus
// keeps, and new games joining by themselves. Backing up an emulator's games
// backs up their saves, never the emulator (crates/core/src/emulibrary.rs).
import { useEffect, useState } from "react";
import { api, errorText, type EmulatorView, type EmuTitle } from "../api";
import { msg, useT } from "../i18n";
import { Stat } from "./kit";
import { Place, PlatformLogo } from "./Platforms";
import { Alert, Badge, Button, Drawer, Hint, Icon, Popconfirm, Spinner, Toggle, useUi } from "./ui";
import "../emulators.css";

/** One emulator's settings and games. */
function EmulatorSection({ view, onChanged }: { view: EmulatorView; onChanged: (keys: string[]) => void | Promise<void> }) {
  const t = useT();
  const e = t.emulators;
  const ui = useUi();
  const { entry } = view;
  const [titles, setTitles] = useState<EmuTitle[] | null>(null);
  const [showHidden, setShowHidden] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);

  const reload = () =>
    api.emulatorTitles(entry.id).then(setTitles, (err) => {
      ui.toast(errorText(err), "bad");
      setTitles([]);
    });
  useEffect(() => {
    void reload();
    // Reloaded when the entry changes (a new program, other folders).
  }, [entry.id, entry.exe, entry.gameDirs.join("|")]);

  const run = async (id: string, f: () => Promise<unknown>) => {
    setBusy(id);
    try {
      await f();
    } catch (err) {
      ui.toast(errorText(err), "bad");
    } finally {
      setBusy(null);
    }
  };

  const changeExe = () =>
    run("exe", async () => {
      const exe = await api.pickExe(entry.exe);
      if (!exe) return;
      await api.emulatorUpdate(entry.id, { exe });
      ui.toast(msg().emulators.moved(view.games.length));
      await onChanged(view.games);
    });

  const addDir = () =>
    run("dir", async () => {
      const dir = await api.pickFolder(msg().emulators.pickDir(view.name));
      if (!dir || entry.gameDirs.includes(dir)) return;
      await api.emulatorUpdate(entry.id, { gameDirs: [...entry.gameDirs, dir] });
      await onChanged([]);
    });

  const removeDir = (dir: string) =>
    run("dir", async () => {
      await api.emulatorUpdate(entry.id, { gameDirs: entry.gameDirs.filter((d) => d !== dir) });
      await onChanged([]);
    });

  const setAuto = (on: boolean) => run("auto", () => api.emulatorUpdate(entry.id, { autoAdd: on }).then(() => onChanged([])));

  const keep = (title: EmuTitle) =>
    run(title.key, async () => {
      const r = await api.emulatorAdd(entry.exe, [title.key]);
      if (r.failed.length) ui.toast(r.failed.map(([n, why]) => `${n}: ${why}`).join("\n"), "bad");
      else ui.toast(msg().emulators.kept(title.name));
      await reload();
      await onChanged(r.games);
    });

  const stop = (title: EmuTitle) =>
    run(title.key, async () => {
      if (!title.game) return;
      await api.removeGame(title.game);
      ui.toast(msg().emulators.stopped(title.name));
      await reload();
      await onChanged([title.game]);
    });

  const setHidden = (title: EmuTitle, hide: boolean) =>
    run(title.key, async () => {
      const ignored = hide ? [...entry.ignored, title.key] : entry.ignored.filter((k) => k !== title.key);
      await api.emulatorUpdate(entry.id, { ignored });
      await reload();
      await onChanged([]);
    });

  // A whole-emulator entry becomes one entry per game with saves.
  const split = () =>
    run("split", async () => {
      if (!view.whole) return;
      const withSaves = (titles ?? []).filter((x) => x.hasSaves && !x.game).map((x) => x.key);
      await api.removeGame(view.whole);
      const r = await api.emulatorAdd(entry.exe, withSaves);
      if (r.failed.length) ui.toast(r.failed.map(([n, why]) => `${n}: ${why}`).join("\n"), "bad");
      ui.toast(msg().emulators.splitDone(r.games.length));
      await reload();
      await onChanged([view.whole, ...r.games]);
    });

  const remove = () =>
    run("remove", async () => {
      await api.emulatorRemove(entry.id);
      ui.toast(msg().emulators.removed(view.name));
      await onChanged(view.games);
    });

  const shown = (titles ?? []).filter((x) => !x.ignored);
  const hidden = (titles ?? []).filter((x) => x.ignored);
  const row = (x: EmuTitle) => {
    const on = !!x.game;
    const toggle = (
      <Toggle checked={on} disabled={!!busy || !!x.via || (!on && !!view.whole)} onChange={(v) => (v ? void keep(x) : undefined)} />
    );
    return (
      <div key={x.key} className="emu-title">
        <span className="emu-title-name" title={x.file ?? x.id}>
          <b>{x.name}</b>
          <span className="emu-title-facts">
            {x.hasSaves ? <Stat icon="file">{e.hasSaves}</Stat> : <span className="muted small">{e.noSaves}</span>}
            {x.via && <Badge tone="muted">{e.via(x.via)}</Badge>}
            {!x.file && !x.via && <span className="muted small">{e.noFile}</span>}
          </span>
        </span>
        {busy === x.key ? (
          <Spinner />
        ) : on && !x.via ? (
          <Popconfirm title={e.stopConfirm(x.name)} confirm={e.stop} onConfirm={() => stop(x)}>
            {toggle}
          </Popconfirm>
        ) : (
          toggle
        )}
        {!on && (
          <button type="button" className="icon-btn icon-btn-sm" title={x.ignored ? e.unhide : e.hide} aria-label={x.ignored ? e.unhide : e.hide} disabled={!!busy} onClick={() => void setHidden(x, !x.ignored)}>
            <Icon name={x.ignored ? "eye" : "eye-off"} size={14} />
          </button>
        )}
      </div>
    );
  };

  return (
    <section className="emu-panel">
      <div className="emu-panel-head">
        <span className="src-tile">{view.logo ? <PlatformLogo logo={view.logo} size={26} /> : <b>{view.name.slice(0, 1)}</b>}</span>
        <span className="emu-text">
          <b>{view.name}</b>
          {view.platform && <span className="muted small">{view.platform}</span>}
        </span>
        {view.portable && <Badge tone="info">{e.portable}</Badge>}
      </div>

      {!view.exeExists && (
        <Alert tone="warn" action={<Button small onClick={changeExe}>{e.findAgain}</Button>}>
          {e.missing}
        </Alert>
      )}
      <div className="field">
        <span className="row space">
          <b className="small">{e.program}</b>
          <Button small icon="folder" onClick={changeExe} disabled={!!busy}>
            {e.change}
          </Button>
        </span>
        <Place icon="drive" path={entry.exe} title={e.program} />
      </div>
      {view.data && (
        <div className="field">
          <b className="small">
            {e.data} <Hint text={e.dataHint} />
          </b>
          <Place icon="archive" path={view.data} title={e.data} />
        </div>
      )}
      {view.perGame && (
        <div className="field">
          <span className="row space">
            <b className="small">
              {e.dirs} <Hint text={e.dirsHint} />
            </b>
            <Button small icon="plus" onClick={addDir} disabled={!!busy}>
              {e.addDir}
            </Button>
          </span>
          {entry.gameDirs.map((d) => (
            <Place key={d} icon="folder" path={d} title={e.dirs} onRemove={() => removeDir(d)} />
          ))}
        </div>
      )}
      {view.perGame && (
        <label className="row space emu-auto">
          <span className="small">
            {e.autoAdd} <Hint text={e.autoAddHint} />
          </span>
          <Toggle checked={entry.autoAdd} disabled={!!busy} onChange={(v) => void setAuto(v)} />
        </label>
      )}

      {view.whole && (
        <Alert
          tone="info"
          action={
            view.perGame ? (
              <Popconfirm title={e.splitConfirm} confirm={e.split} onConfirm={split}>
                <Button small disabled={!!busy}>
                  {e.split}
                </Button>
              </Popconfirm>
            ) : undefined
          }
        >
          {e.whole}
        </Alert>
      )}

      {view.perGame && (
        <div className="field">
          <b className="small">
            {e.games} <Hint text={e.gamesHint} />
          </b>
          {!titles ? (
            <div className="center pad">
              <Spinner />
            </div>
          ) : shown.length === 0 ? (
            <p className="muted small">{e.none}</p>
          ) : (
            <div className="emu-titles">{shown.map(row)}</div>
          )}
          {hidden.length > 0 && (
            <>
              <button type="button" className="link small" onClick={() => setShowHidden((v) => !v)}>
                {e.hidden(hidden.length)}
              </button>
              {showHidden && <div className="emu-titles">{hidden.map(row)}</div>}
            </>
          )}
        </div>
      )}

      <div className="row">
        <Popconfirm title={e.removeConfirm(view.name, view.games.length)} confirm={e.remove} danger onConfirm={remove}>
          <button type="button" className="link small danger" disabled={!!busy}>
            {e.remove}
          </button>
        </Popconfirm>
      </div>
    </section>
  );
}

/**
 * The drawer the 「管理」 button of an emulator's group opens: one section per
 * emulator whose games are in the group (usually one).
 */
export function EmulatorPanel({ views, onClose, onChanged }: { views: EmulatorView[]; onClose: () => void; onChanged: (keys: string[]) => void | Promise<void> }) {
  const t = useT();
  const title = views.length === 1 ? t.emulators.manageTitle(views[0].name) : t.emulators.manageMany;
  return (
    <Drawer title={title} onClose={onClose} width={520}>
      {views.map((v) => (
        <EmulatorSection key={v.entry.id} view={v} onChanged={onChanged} />
      ))}
    </Drawer>
  );
}
