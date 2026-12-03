// The big screen's own file browser: choosing a folder (a cloud folder, an
// emulator, a folder to scan, where game files go) or a file with the
// controller, where the system's file dialog needs a mouse or doesn't come up
// at all (Steam's Game Mode). A opens a folder or picks a file, X picks the
// folder shown, LB goes up, Y shows hidden folders, B cancels. Picking a
// folder may list files too (`onFile`: the programs of a games folder),
// picked with A. The places row starts from the home folder, a drive, an SD
// card or a USB drive.
import { useEffect, useState } from "react";
import { api, errorText, type DirListing } from "../api";
import { Icon, Spinner } from "../components/ui";
import { useT } from "../i18n";
import { focusFirst, Glyph, Hints, useButtons } from "./nav";

export function Browse({
  title,
  mode,
  exts,
  start,
  onPick,
  onFile,
  list: from,
  onCancel,
}: {
  title: string;
  /** `folder`: pick the folder shown; `file`: pick one of the files listed. */
  mode: "folder" | "file";
  /** The files listed, by extension ("" none, "*" any): in `file` mode, and in `folder` mode with `onFile`. */
  exts?: string[];
  start?: string | null;
  onPick: (path: string) => void;
  /** `folder` mode: files are listed too, and one was picked. */
  onFile?: (path: string) => void;
  /** Folders that aren't this device's (the user's cloud): what one holds, the top for null. */
  list?: (path: string | null) => Promise<DirListing>;
  onCancel: () => void;
}) {
  const t = useT();
  const b = t.handheld.browse;
  const [at, setAt] = useState<string | null>(start ?? null);
  const [hidden, setHidden] = useState(false);
  const [list, setList] = useState<DirListing | null>(null);
  const [error, setError] = useState<string | null>(null);
  const files = mode === "file" || !!onFile ? (exts ?? ["*"]) : null;
  const hereLabel = from ? t.gameBackup.outside.useFolder : b.pickHere;
  const pickFile = mode === "file" ? onPick : onFile;

  const read = (path: string | null) => (from ? from(path) : api.browseDir(path, files, hidden));

  useEffect(() => {
    let live = true;
    setError(null);
    read(at).then(
      (l) => {
        if (!live) return;
        setList(l);
      },
      (e) => {
        if (!live) return;
        setError(errorText(e));
        // Somewhere that can't be opened (gone, no permission): back to the start.
        if (list === null && at !== null) read(null).then((l) => live && setList(l), () => undefined);
      },
    );
    return () => void (live = false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [at, hidden]);

  // Once the list is drawn: before that the only button to highlight is Cancel, and A would close the browser.
  useEffect(() => {
    if (!list) return;
    const id = requestAnimationFrame(focusFirst);
    return () => cancelAnimationFrame(id);
  }, [list]);

  const up = () => list?.parent && setAt(list.parent);
  const pickHere = () => list && mode === "folder" && onPick(list.path);
  useButtons({ b: onCancel, lb: up, x: pickHere, y: () => !from && setHidden((h) => !h) });

  return (
    <div className="hh-dialog-back" data-nav-scope>
      <div className="hh-dialog hh-browse">
        <h2>{title}</h2>
        <div className="hh-places" role="list">
          {(list?.places ?? []).map((p) => (
            <button key={p.path} data-nav className={`hh-chip${list?.path === p.path ? " on" : ""}`} onClick={() => setAt(p.path)}>
              <Icon name="folder" size={18} /> {p.label}
            </button>
          ))}
        </div>
        <p className="hh-path mono">{list?.path ?? "…"}</p>
        {error && <p className="hh-warn">{error}</p>}
        {!list ? (
          <div className="hh-center">
            <Spinner />
          </div>
        ) : (
          <div className="hh-list hh-browse-list">
            {list.parent && (
              <button data-nav className="hh-list-row" onClick={up}>
                <Icon name="arrow-up" size={20} /> {b.up}
              </button>
            )}
            {list.entries.map((e, i) => (
              <button
                key={e.path}
                data-nav
                data-autofocus={i === 0 || undefined}
                className={`hh-list-row${e.dir ? "" : " file"}`}
                onClick={() => (e.dir ? setAt(e.path) : pickFile?.(e.path))}
              >
                <Icon name={e.dir ? "folder" : "file"} size={20} /> {e.name}
              </button>
            ))}
            {list.entries.length === 0 && <p className="muted">{from ? t.gameBackup.outside.empty : mode === "file" ? b.emptyFiles : files ? b.emptyBoth : b.empty}</p>}
            {list.more && <p className="muted">{b.more}</p>}
          </div>
        )}
        <div className="hh-dialog-buttons">
          {mode === "folder" && (
            <button data-nav className="primary" onClick={pickHere} disabled={!list}>
              <Glyph b="x" /> {hereLabel}
            </button>
          )}
          <button data-nav onClick={onCancel}>
            <Glyph b="b" /> {t.handheld.cancel}
          </button>
        </div>
        <Hints
          items={[
            ["a", pickFile ? b.openOrPick : b.open],
            ...(mode === "folder" ? ([["x", hereLabel]] as Array<["x", string]>) : []),
            ["lb", b.up],
            ...(from ? [] : ([["y", hidden ? b.hideHidden : b.showHidden]] as Array<["y", string]>)),
            ["b", t.handheld.cancel],
          ]}
        />
      </div>
    </div>
  );
}
