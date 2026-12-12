// Where the game's saves are on this device (the game page's card, and the
// big screen's game settings): the real folders, a click opens one, and
// another folder can be picked in the place of one (crates/core/src/saveplaces.rs).
import { useCallback, useEffect, useState } from "react";
import { api, errorText, type GameView } from "../api";
import type { PlacesBefore, SaveFolder, SaveFolders } from "../bindings";
import { bytes } from "../format";
import { msg, useT } from "../i18n";
import { Badge, Button, Hint, Icon, PathLink, Skeleton, useUi } from "./ui";

/** Folders shown before "N more". */
const SHOWN = 3;

/**
 * The folders, read again when the saves here changed (`stamp`), and what
 * can be done about them. `onChanged`: look at the game again.
 */
export function useSavePlaces(game: GameView | undefined, stamp: string, onChanged: () => Promise<void>) {
  const ui = useUi();
  const key = game?.key;
  const [data, setData] = useState<SaveFolders | null>(null);
  const [tick, setTick] = useState(0);
  useEffect(() => setData(null), [key]);
  useEffect(() => {
    if (!key) return;
    let live = true;
    api.saveFolders(key).then(
      (d) => live && setData(d),
      () => live && setData({ folders: [], fixedBy: null, canReset: false }),
    );
    return () => void (live = false);
  }, [key, stamp, tick]);

  const again = useCallback(async () => {
    setTick((n) => n + 1);
    await onChanged();
  }, [onChanged]);

  /** Does it, says so with a way back, and looks at the game again. */
  const apply = async (work: (key: string) => Promise<PlacesBefore | null>, done: string) => {
    if (!key) return;
    try {
      const before = await work(key);
      if (!before) return ui.toast(msg().game.savePlaces.same, "info");
      ui.toast(done, "ok", {
        label: msg().savelib.undo,
        run: () => api.putBackSaveFolders(key, before).then(again, (e) => ui.toast(errorText(e), "bad")),
      });
      await again();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  return {
    data,
    /** The folder `to` in the place of `from`; null: the first one. */
    change: (from: string | null, to: string) => apply((k) => api.changeSaveFolder(k, from, to), msg().game.savePlaces.changed),
    reset: () => apply((k) => api.resetSaveFolders(k), msg().game.savePlaces.resetDone),
  };
}

/** What is in a folder, in a few words. */
export function folderNote(f: SaveFolder): string {
  const p = msg().game.savePlaces;
  return f.files > 0 ? p.count(f.files, bytes(f.size)) : p.empty;
}

export function SavePlaces({
  game,
  stamp,
  onOpen,
  onChanged,
}: {
  game: GameView;
  stamp: string;
  /** Opens a folder in the file manager. */
  onOpen: (path: string) => void;
  onChanged: () => Promise<void>;
}) {
  const t = useT();
  const p = t.game.savePlaces;
  const { data, change, reset } = useSavePlaces(game, stamp, onChanged);
  const [all, setAll] = useState(false);

  const pick = async (from: string | null) => {
    const dir = await api.pickFolder(p.pickTitle, from ?? game.install);
    if (dir) await change(from, dir);
  };

  const folders = data?.folders ?? [];
  const rows = all ? folders : folders.slice(0, SHOWN);
  return (
    <section className="panel save-places">
      <div className="panel-head">
        <Icon name="folder" />
        <h3>{p.title}</h3>
        <Hint text={p.hint} />
        <span className="grow" />
        {data?.fixedBy && <span className="muted small">{p.fixed[data.fixedBy]}</span>}
      </div>
      {!data ? (
        <Skeleton kind="line" count={2} />
      ) : folders.length === 0 ? (
        <>
          <p className="muted">{p.none}</p>
          {/* Saves in the cloud without a place here: the notice at the top of the page asks for the folder. */}
          {!data.fixedBy && !game.unplaced && (
            <div className="row">
              <Button small kind="primary" icon="folder" onClick={() => pick(null)} disabled={game.running}>
                {p.choose}
              </Button>
            </div>
          )}
        </>
      ) : (
        <ul className="save-place-list">
          {rows.map((f) => (
            <li key={f.path} className="save-place">
              {f.exists ? <PathLink path={f.path} onOpen={() => onOpen(f.path)} /> : <code className="path">{f.path}</code>}
              <div className="save-place-foot">
                {f.exists ? <span className="muted small">{folderNote(f)}</span> : <Badge tone="warn">{p.gone}</Badge>}
                <span className="grow" />
                {!data.fixedBy && (
                  <Button small icon="edit" onClick={() => pick(f.path)} disabled={game.running} title={p.changeOf(f.path)}>
                    {p.change}
                  </Button>
                )}
              </div>
            </li>
          ))}
        </ul>
      )}
      {(folders.length > rows.length || (data?.canReset && !data.fixedBy)) && (
        <div className="row">
          {folders.length > rows.length && (
            <button type="button" className="link small" onClick={() => setAll(true)}>
              {p.more(folders.length - rows.length)}
            </button>
          )}
          {data?.canReset && !data.fixedBy && (
            <Button small kind="ghost" icon="restore" onClick={reset} disabled={game.running}>
              {p.reset}
            </Button>
          )}
        </div>
      )}
    </section>
  );
}
