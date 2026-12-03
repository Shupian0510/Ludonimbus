// Restore dialog → "Big files" (docs/archive/plan-game-backup.md, section 10):
// where each big file comes from. From the backup (or where it points in the
// cloud) unless the user chooses a copy they have already, on this device or
// in their cloud; the copies are told by content.
import { useState } from "react";
import { errorText } from "../api";
import { bytes } from "../format";
import { BackupRestoreFile, CloudPicked, gameBackupApi, Targets } from "../gameBackupApi";
import { useT } from "../i18n";
import { CloudBrowser, nameOf, usePicking } from "./GameBackupOutside";
import { Button, Hint, Modal, Spinner, useUi } from "./ui";

/** The copy chosen for a file: its place on this device or in the cloud. */
export type Copy = { here: string } | { cloud: string };
export type Copies = { [logical in string]: Copy };

/** The copies chosen, as a restore takes them. */
export function copyTargets(copies: Copies): Pick<Targets, "provided" | "fromCloud"> {
  const out: Pick<Targets, "provided" | "fromCloud"> = { provided: {}, fromCloud: {} };
  for (const [k, c] of Object.entries(copies)) {
    if ("here" in c) out.provided[k] = c.here;
    else out.fromCloud[k] = c.cloud;
  }
  return out;
}

/** Files nothing is known for yet: the restore can't start without them. */
export const missing = (files: BackupRestoreFile[], copies: Copies) => files.filter((f) => f.source === "user" && !copies[f.logical]);

/** Take the files found: the one a copy was chosen for, and any without a copy yet. */
export function take(copies: Copies, found: CloudPicked["found"], want: string | null, where: "here" | "cloud"): { copies: Copies; taken: number } {
  const taken = Object.entries(found).filter(([k]) => k === want || !copies[k]);
  const add = taken.map(([k, p]): [string, Copy] => [k, where === "here" ? { here: p } : { cloud: p }]);
  return { copies: { ...copies, ...Object.fromEntries(add) }, taken: taken.length };
}

export function RestoreFilesDialog({
  gameKey,
  version,
  targets,
  files,
  copies,
  google,
  onChange,
  onBack,
}: {
  gameKey: string;
  version: string;
  targets: Targets;
  files: BackupRestoreFile[];
  copies: Copies;
  /** Google Drive: files are chosen in the browser. */
  google: boolean;
  onChange: (copies: Copies) => void;
  onBack: () => void;
}) {
  const t = useT();
  const o = t.gameBackup.outside;
  const r = t.gameBackup.restore;
  const ui = useUi();
  const { picking, pick, stop } = usePicking();
  /** Browsing the cloud, for one file's copy (its place in the backup) or any. */
  const [browse, setBrowse] = useState<{ want: string | null } | null>(null);
  /** What is being waited for. */
  const [waiting, setWaiting] = useState("");

  const choose = (want: string | null, where: "here" | "cloud", byFile: boolean, text: string, work: () => Promise<CloudPicked>) => {
    setWaiting(text);
    void pick(work, ({ picked, found }) => {
      if (picked === 0 && (where === "here" || google)) return;
      const next = take(copies, found, want, where);
      onChange(next.copies);
      const name = byFile && want !== null && !found[want] ? files.find((f) => f.logical === want)?.name : undefined;
      if (name) ui.toast(o.notSame(name), "bad");
      else ui.toast(o.found(next.taken), next.taken ? "ok" : "info");
    });
  };
  const here = (want: string | null) => choose(want, "here", true, r.checking, () => gameBackupApi.restoreHere(gameKey, version, targets, null));
  const cloud = (want: string | null) =>
    google ? choose(want, "cloud", true, o.picking, () => gameBackupApi.restorePick(gameKey, version, targets, want)) : setBrowse({ want });

  const change = (f: BackupRestoreFile, to: string) => {
    if (to === "here") here(f.logical);
    else if (to === "cloud") cloud(f.logical);
    else {
      const next = { ...copies };
      delete next[f.logical];
      onChange(next);
    }
  };

  if (browse) {
    return (
      <CloudBrowser
        onPick={(dir, paths) => {
          setBrowse(null);
          choose(browse.want, "cloud", dir === null, o.comparing, () => gameBackupApi.restoreMatch(gameKey, version, targets, browse.want, dir, paths));
        }}
        onBack={() => setBrowse(null)}
      />
    );
  }
  return (
    <Modal
      title={r.filesTitle}
      onClose={onBack}
      wide
      footer={
        <Button kind="primary" disabled={picking} onClick={onBack}>
          {o.back}
        </Button>
      }
    >
      {picking ? (
        <div className="row">
          <Spinner />
          <span className="muted small grow">{waiting}</span>
          <Button key="stop" small onClick={stop}>
            {t.common.cancel}
          </Button>
        </div>
      ) : (
        <div className="row">
          <Button key="here" small icon="file" onClick={() => here(null)}>
            {r.fromHere}
          </Button>
          <Button key="cloud" small icon="cloud" onClick={() => cloud(null)}>
            {google ? o.pickFiles : o.find}
          </Button>
          <Hint text={r.filesHint} />
        </div>
      )}
      <div className="gb-outside">
        {files.map((f) => {
          const c = copies[f.logical];
          const where = !c ? "none" : "here" in c ? "here" : "cloud";
          const path = !c ? f.source === "cloud" ? f.cloud : null : "here" in c ? c.here : c.cloud;
          return (
            <div key={f.logical} className="gb-outside-row">
              <div className="gb-outside-file">
                <span className="small" title={f.logical}>
                  {f.name}
                </span>
                <span className="muted small">{bytes(f.size)}</span>
              </div>
              <select className="input select" value={where} disabled={picking} onChange={(e) => change(f, e.target.value)}>
                <option value="none">{r.source[f.source]}</option>
                <option value="here">{r.here}</option>
                <option value="cloud">{r.inCloud}</option>
              </select>
              {(path || f.attachment) && (
                <div className="row gb-outside-more">
                  {path ? <code className="path grow">{google && where !== "here" ? nameOf(path) : path}</code> : <span className="grow" />}
                  {c && (
                    <Button small disabled={picking} onClick={() => ("here" in c ? here(f.logical) : cloud(f.logical))}>
                      {o.choose}
                    </Button>
                  )}
                  {f.attachment && (
                    <Button
                      small
                      kind="ghost"
                      icon="file"
                      onClick={() => gameBackupApi.openAttachment(gameKey, version, f.logical).catch((e) => ui.toast(errorText(e), "bad"))}
                    >
                      {r.attachment}
                    </Button>
                  )}
                </div>
              )}
            </div>
          );
        })}
      </div>
    </Modal>
  );
}
