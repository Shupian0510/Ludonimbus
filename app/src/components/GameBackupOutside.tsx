// Game page → Game files → "Big files"
// (docs/archive/plan-game-backup.md, section 10): big files the backup keeps out of
// the upload, either pointing at their copy already in the user's cloud
// (restoring downloads it from there) or by checksum alone (restoring asks
// for the file and checks it), with perhaps a small attachment. The user
// chooses a folder or files of the cloud, and the game's are told by content.
// Google Drive shows Ludonimbus no folders: there the files are chosen in
// Google's picker, in the browser.
import { useEffect, useRef, useState } from "react";
import { api, errorText } from "../api";
import { bytes } from "../format";
import { BackupExternal, BackupFile, CloudEntry, CloudPicked, gameBackupApi } from "../gameBackupApi";
import { useT } from "../i18n";
import { Alert, Button, Hint, Icon, Modal, Spinner, useUi } from "./ui";

type Choice = "upload" | "cloud" | "hash";
const choiceOf = (x: BackupExternal | undefined): Choice => (!x ? "upload" : x.cloud !== null ? "cloud" : "hash");
export const nameOf = (p: string) => p.split(/[\\/]/).pop() ?? p;

/** Waiting for files to be chosen and compared. `stop` drops it: the choice isn't wanted any more. */
export function usePicking() {
  const ui = useUi();
  const [picking, setPicking] = useState(false);
  const stopped = useRef(false);
  const busy = useRef(false);
  const stop = () => {
    stopped.current = true;
    if (busy.current) void api.cloudCancelLogin();
  };
  useEffect(() => stop, []);
  const pick = async (work: () => Promise<CloudPicked>, done: (chosen: CloudPicked) => void) => {
    if (busy.current) return;
    stopped.current = false;
    busy.current = true;
    setPicking(true);
    try {
      const chosen = await work();
      if (!stopped.current) done(chosen);
    } catch (e) {
      if (!stopped.current) ui.toast(errorText(e), "bad");
    } finally {
      busy.current = false;
      setPicking(false);
    }
  };
  return { picking, pick, stop };
}

export function OutsideFilesDialog({
  gameKey,
  external,
  google,
  onSave,
  onClose,
}: {
  gameKey: string;
  external: { [key in string]: BackupExternal };
  /** Google Drive: files are chosen in the browser. */
  google: boolean;
  onSave: (external: { [key in string]: BackupExternal }) => Promise<void>;
  onClose: () => void;
}) {
  const t = useT();
  const o = t.gameBackup.outside;
  const ui = useUi();
  const [files, setFiles] = useState<BackupFile[] | null>(null);
  const [draft, setDraft] = useState<{ [key in string]: BackupExternal }>(() => ({ ...external }));
  /** Browsing the cloud, for one file's copy (its place in the backup) or any. */
  const [browse, setBrowse] = useState<{ want: string | null } | null>(null);
  const { picking, pick, stop } = usePicking();

  useEffect(() => {
    gameBackupApi.files(gameKey).then(setFiles, (e) => {
      ui.toast(errorText(e), "bad");
      setFiles([]);
    });
  }, [gameKey]);

  /** Take the game's files among those chosen: one that was asked for (its place in the backup), and any without a choice yet. `byFile`: files were chosen, not a folder. */
  const match = (want: string | null, byFile: boolean, chosen: () => Promise<CloudPicked>) =>
    pick(chosen, ({ picked, found }) => {
      const taken = Object.entries(found).filter(([k]) => k === want || !draft[k]);
      setDraft((d) => ({ ...d, ...Object.fromEntries(taken.map(([k, cloud]) => [k, { cloud, attachment: d[k]?.attachment ?? null }])) }));
      const name = byFile && want !== null && !found[want] ? nameOf(files?.find((f) => f.logical === want)?.path ?? want) : null;
      if (picked === 0 && google) ui.toast(o.nothingPicked, "info");
      else if (name !== null) ui.toast(o.notSame(name), "bad");
      else ui.toast(o.found(taken.length), taken.length ? "ok" : "info");
    });

  const choose = (want: string | null) => (google ? void match(want, true, () => gameBackupApi.cloudPick(gameKey)) : setBrowse({ want }));

  const set = (logical: string, x: BackupExternal | null) =>
    setDraft((d) => {
      const next = { ...d };
      if (x) next[logical] = x;
      else delete next[logical];
      return next;
    });

  const change = (f: BackupFile, c: Choice) => {
    const had = draft[f.logical];
    if (c === "upload") set(f.logical, null);
    else if (c === "hash") set(f.logical, { cloud: null, attachment: had?.attachment ?? null });
    else choose(f.logical);
  };

  const attach = async (f: BackupFile) => {
    try {
      const p = await gameBackupApi.pickAttachment();
      if (p) set(f.logical, { cloud: draft[f.logical]?.cloud ?? null, attachment: p });
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  if (browse) {
    return (
      <CloudBrowser
        onPick={(dir, paths) => {
          setBrowse(null);
          void match(browse.want, dir === null, () => gameBackupApi.cloudMatch(gameKey, dir, paths));
        }}
        onBack={() => setBrowse(null)}
      />
    );
  }
  return (
    <Modal
      title={o.title}
      onClose={onClose}
      wide
      footer={
        <>
          <Button onClick={onClose}>{t.common.cancel}</Button>
          <Button kind="primary" disabled={!files || picking} onClick={() => onSave(draft)}>
            {t.common.save}
          </Button>
        </>
      }
    >
      <p className="muted small">{o.intro}</p>
      {picking ? (
        <div className="row">
          <Spinner />
          <span className="muted small grow">{google ? o.picking : o.comparing}</span>
          <Button key="stop" small onClick={stop}>
            {t.common.cancel}
          </Button>
        </div>
      ) : (
        <div className="row">
          <Button key="pick" small icon="cloud" disabled={!files?.length} onClick={() => choose(null)}>
            {google ? o.pickFiles : o.find}
          </Button>
          <Hint text={google ? o.pickHint : o.findHint} />
        </div>
      )}
      {!files ? (
        <Spinner />
      ) : files.length === 0 ? (
        <p className="muted small">{o.none}</p>
      ) : (
        <div className="gb-outside">
          {files.map((f) => {
            const x = draft[f.logical];
            const c = choiceOf(x);
            return (
              <div key={f.logical} className="gb-outside-row">
                <div className="gb-outside-file">
                  <span className="small" title={f.path}>
                    {nameOf(f.path)}
                  </span>
                  <span className="muted small">{bytes(f.size)}</span>
                </div>
                <select className="input select" value={c} disabled={picking} onChange={(e) => change(f, e.target.value as Choice)}>
                  <option value="upload">{o.upload}</option>
                  <option value="cloud">{o.inCloud}</option>
                  <option value="hash">{o.hashOnly}</option>
                </select>
                {c === "cloud" && (
                  <div className="row gb-outside-more">
                    <code className="path grow">{google ? nameOf(x?.cloud ?? "") : x?.cloud}</code>
                    <Button small disabled={picking} onClick={() => choose(f.logical)}>
                      {o.choose}
                    </Button>
                  </div>
                )}
                {c === "hash" && (
                  <div className="row gb-outside-more">
                    {x?.attachment ? (
                      <>
                        <span className="small grow">{o.attached(nameOf(x.attachment))}</span>
                        <Button small kind="ghost" icon="x" title={t.gameBackup.card.remove} onClick={() => set(f.logical, { cloud: null, attachment: null })} />
                      </>
                    ) : (
                      <>
                        <Button small icon="file" onClick={() => attach(f)}>
                          {o.attach}
                        </Button>
                        <Hint text={o.attachHint} />
                      </>
                    )}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}
    </Modal>
  );
}

/** The user's cloud from the top of the drive: folders to walk, one to choose, or files. */
export function CloudBrowser({ onPick, onBack }: { onPick: (dir: string | null, paths: string[]) => void; onBack: () => void }) {
  const t = useT();
  const o = t.gameBackup.outside;
  const [dir, setDir] = useState("");
  const [entries, setEntries] = useState<CloudEntry[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [chosen, setChosen] = useState<string[]>([]);

  useEffect(() => {
    let live = true;
    setEntries(null);
    setError(null);
    gameBackupApi.cloudList(dir).then(
      (e) => live && setEntries(e),
      (e) => live && setError(errorText(e)),
    );
    return () => void (live = false);
  }, [dir]);

  const parts = dir ? dir.split("/") : [];
  const join = (name: string) => (dir ? `${dir}/${name}` : name);
  const toggle = (path: string) => setChosen((c) => (c.includes(path) ? c.filter((x) => x !== path) : [...c, path]));
  return (
    <Modal
      title={o.browseTitle}
      onClose={onBack}
      wide
      footer={
        <>
          <Button onClick={onBack}>{o.back}</Button>
          {chosen.length ? (
            <Button key="files" kind="primary" onClick={() => onPick(null, chosen)}>
              {o.useFiles(chosen.length)}
            </Button>
          ) : (
            <Button key="folder" kind="primary" icon="search" disabled={!entries} onClick={() => onPick(dir, [])}>
              {o.useFolder}
            </Button>
          )}
        </>
      }
    >
      <div className="row gb-crumbs">
        <button className="link small" onClick={() => setDir("")}>
          {o.top}
        </button>
        {parts.map((p, i) => (
          <span key={i} className="row">
            <Icon name="chevron" size={12} />
            <button className="link small" onClick={() => setDir(parts.slice(0, i + 1).join("/"))}>
              {p}
            </button>
          </span>
        ))}
      </div>
      {error ? (
        <Alert tone="bad">{error}</Alert>
      ) : !entries ? (
        <Spinner />
      ) : entries.length === 0 ? (
        <p className="muted small">{o.empty}</p>
      ) : (
        <div className="gb-cloud-list">
          {entries.map((e) =>
            e.isDir ? (
              <button key={e.name} className="gb-cloud-item" onClick={() => setDir(join(e.name))}>
                <Icon name="folder" size={14} />
                <span className="grow">{e.name}</span>
              </button>
            ) : (
              <label key={e.name} className="gb-cloud-item">
                <input type="checkbox" checked={chosen.includes(join(e.name))} onChange={() => toggle(join(e.name))} />
                <span className="grow">{e.name}</span>
                <span className="muted small">{bytes(e.size)}</span>
              </label>
            ),
          )}
        </div>
      )}
    </Modal>
  );
}
