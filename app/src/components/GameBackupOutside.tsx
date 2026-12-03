// Game page → Game files → "Big files"
// (docs/archive/plan-game-backup.md, section 10): big files the backup keeps out of
// the upload, either pointing at their copy already in the user's cloud
// (restoring downloads it from there) or by checksum alone (restoring asks
// for the file and checks it), with perhaps a small attachment.
import { useEffect, useState } from "react";
import { errorText } from "../api";
import { bytes } from "../format";
import { BackupExternal, BackupFile, CloudEntry, gameBackupApi } from "../gameBackupApi";
import { useT } from "../i18n";
import { Alert, Button, Hint, Icon, Modal, Spinner, useUi } from "./ui";

type Choice = "upload" | "cloud" | "hash";
/** `cloud: ""`: in the cloud, but no file picked there yet. */
const choiceOf = (x: BackupExternal | undefined): Choice => (!x ? "upload" : x.cloud !== null ? "cloud" : "hash");
const nameOf = (p: string) => p.split(/[\\/]/).pop() ?? p;

export function OutsideFilesDialog({
  gameKey,
  external,
  unsupported,
  onSave,
  onClose,
}: {
  gameKey: string;
  external: { [key in string]: BackupExternal };
  /** Why files already in this cloud can't be used (null: they can). */
  unsupported: string | null;
  onSave: (external: { [key in string]: BackupExternal }) => Promise<void>;
  onClose: () => void;
}) {
  const t = useT();
  const o = t.gameBackup.outside;
  const ui = useUi();
  const [files, setFiles] = useState<BackupFile[] | null>(null);
  const [draft, setDraft] = useState<{ [key in string]: BackupExternal }>(() => ({ ...external }));
  /** Browsing the cloud: to pick one file's copy (its place in the backup), or a folder to find copies in (null). */
  const [browse, setBrowse] = useState<{ pick: string | null } | null>(null);

  useEffect(() => {
    gameBackupApi.files(gameKey).then(setFiles, (e) => {
      ui.toast(errorText(e), "bad");
      setFiles([]);
    });
  }, [gameKey]);

  const set = (logical: string, x: BackupExternal | null) =>
    setDraft((d) => {
      const next = { ...d };
      if (x) next[logical] = x;
      else delete next[logical];
      return next;
    });

  const choose = (f: BackupFile, c: Choice) => {
    const had = draft[f.logical];
    if (c === "upload") set(f.logical, null);
    else if (c === "hash") set(f.logical, { cloud: null, attachment: had?.attachment ?? null });
    else {
      set(f.logical, { cloud: had?.cloud ?? "", attachment: had?.attachment ?? null });
      if (!had?.cloud) setBrowse({ pick: f.logical });
    }
  };

  const attach = async (f: BackupFile) => {
    try {
      const p = await gameBackupApi.pickAttachment();
      if (p) set(f.logical, { cloud: draft[f.logical]?.cloud ?? null, attachment: p });
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const picked = async (path: string) => {
    const pick = browse?.pick;
    setBrowse(null);
    if (pick) {
      set(pick, { cloud: path, attachment: draft[pick]?.attachment ?? null });
      return;
    }
    try {
      const found = await gameBackupApi.cloudMatch(gameKey, path);
      const n = Object.keys(found).filter((k) => !draft[k] || draft[k].cloud === "").length;
      setDraft((d) => {
        const next = { ...d };
        for (const [k, cloud] of Object.entries(found)) if (!next[k] || next[k].cloud === "") next[k] = { cloud, attachment: null };
        return next;
      });
      ui.toast(o.found(n), n ? "ok" : "info");
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const unfinished = Object.values(draft).some((x) => x.cloud === "");

  if (browse) {
    return <CloudBrowser pickFile={!!browse.pick} onPick={picked} onBack={() => setBrowse(null)} />;
  }
  return (
    <Modal
      title={o.title}
      onClose={onClose}
      wide
      footer={
        <>
          <Button onClick={onClose}>{t.common.cancel}</Button>
          <Button kind="primary" disabled={unfinished || !files} onClick={() => onSave(draft)}>
            {t.common.save}
          </Button>
        </>
      }
    >
      <p className="muted small">{o.intro}</p>
      {unsupported ? (
        <Alert tone="info">{unsupported}</Alert>
      ) : (
        <div className="row">
          <Button small icon="search" onClick={() => setBrowse({ pick: null })}>
            {o.find}
          </Button>
          <Hint text={o.findHint} />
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
                <select className="input select" value={c} onChange={(e) => choose(f, e.target.value as Choice)}>
                  <option value="upload">{o.upload}</option>
                  <option value="cloud" disabled={!!unsupported}>
                    {o.inCloud}
                  </option>
                  <option value="hash">{o.hashOnly}</option>
                </select>
                {c === "cloud" && (
                  <div className="row gb-outside-more">
                    {x?.cloud ? <code className="path grow">{x.cloud}</code> : <span className="muted small grow">{o.noPath}</span>}
                    <Button small onClick={() => setBrowse({ pick: f.logical })}>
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

/** The user's cloud from the top of the drive: folders to walk, a file or a folder to pick. */
function CloudBrowser({ pickFile, onPick, onBack }: { pickFile: boolean; onPick: (path: string) => void; onBack: () => void }) {
  const t = useT();
  const o = t.gameBackup.outside;
  const [dir, setDir] = useState("");
  const [entries, setEntries] = useState<CloudEntry[] | null>(null);
  const [error, setError] = useState<string | null>(null);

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
  return (
    <Modal
      title={o.browseTitle}
      onClose={onBack}
      wide
      footer={
        <>
          <Button onClick={onBack}>{o.back}</Button>
          {!pickFile && (
            <Button kind="primary" icon="search" onClick={() => onPick(dir)}>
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
              <button key={e.name} className="gb-cloud-item" disabled={!pickFile} onClick={() => onPick(join(e.name))}>
                <Icon name="file" size={14} />
                <span className="grow">{e.name}</span>
                <span className="muted small">{bytes(e.size)}</span>
              </button>
            ),
          )}
        </div>
      )}
    </Modal>
  );
}
