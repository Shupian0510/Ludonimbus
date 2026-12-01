// Big screen game page → "Game files" (docs/archive/plan-game-backup.md): back up
// with this game's settings, and restore the newest version to where its
// files were. Choosing folders and providing files that weren't uploaded
// stay in desktop mode, which this says when a restore needs them.
import { useEffect, useState } from "react";
import { errorText } from "../api";
import { Icon, ProgressBar, useUi } from "../components/ui";
import { bytes, dateTime } from "../format";
import { BackupFinished, BackupInfo, BackupJob, gameBackupApi, Targets } from "../gameBackupApi";
import { useT } from "../i18n";
import { useTauriEvent } from "../useTauriEvent";

export function GameFiles({ gameKey, running }: { gameKey: string; running: boolean }) {
  const t = useT();
  const f = t.handheld.files;
  const ui = useUi();
  const [info, setInfo] = useState<BackupInfo | null>(null);
  const [job, setJob] = useState<BackupJob | null>(null);
  /** Files a restore needs from the user (they're picked in desktop mode). */
  const [needed, setNeeded] = useState<number | null>(null);

  const load = () =>
    gameBackupApi.info(gameKey).then(
      (i) => {
        setInfo(i);
        setJob(i.job);
      },
      () => setInfo(null),
    );
  useEffect(() => {
    load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [gameKey]);
  useTauriEvent<{ key: string; job: BackupJob }>("game-backup-progress", (p) => {
    if (p.key === gameKey) setJob(p.job);
  });
  useTauriEvent<BackupFinished>("game-backup-finished", (e) => {
    if (e.key !== gameKey) return;
    setJob(null);
    ui.toast(e.message, e.ok ? "ok" : e.cancelled ? "info" : "bad");
    load();
  });

  // Where a restore goes without asking: the program already here (or the
  // folder it was backed up from), the game files' folder from last time.
  const d = info?.restore;
  const latest = info?.versions[0];
  const program = d ? (d.installedProgram ?? d.programDir) : null;
  const targets: Targets | null =
    d && latest && !(d.hasProgram && !program) && !(d.hasContent && !d.contentDir)
      ? { program: program ?? d.contentDir ?? "", restoreProgram: d.hasProgram && !d.installedProgram, content: d.hasContent ? d.contentDir : null, provided: {} }
      : null;
  useEffect(() => {
    setNeeded(null);
    if (!targets || !latest) return;
    let live = true;
    gameBackupApi.needs(gameKey, latest.id, targets).then(
      (n) => live && setNeeded(n.length),
      () => live && setNeeded(0),
    );
    return () => void (live = false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [gameKey, latest?.id, targets?.program, targets?.content]);

  if (!info || !info.hasCloud || (info.notEligible && info.versions.length === 0)) return null;

  const run = async (work: () => Promise<void>, kind: BackupJob["kind"]) => {
    try {
      await work();
      setJob({ kind, phase: "starting", done: 0, total: 0, uploaded: 0, elapsedSecs: 0, target: null });
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  const canBackup = info.rootExists && !info.notEligible;
  return (
    <section>
      <h2>{f.title}</h2>
      <p className="muted">{latest ? f.latest(dateTime(latest.createdAt), bytes(latest.totalSize)) : f.none}</p>
      {job ? (
        <div className="hh-files-job">
          <span>{t.gameBackup.card.phase[job.phase] ?? job.phase}</span>
          <ProgressBar value={job.total > 0 ? Math.min(1, job.done / job.total) : null} />
        </div>
      ) : (
        <>
          {(canBackup || latest) && (
            <div className="hh-row">
              {canBackup && (
                <button data-nav onClick={() => run(() => gameBackupApi.start(gameKey), "backup")} disabled={running}>
                  <Icon name="upload" size={20} /> {f.backup}
                </button>
              )}
              {latest && (
                <button
                  data-nav
                  title={f.restoring}
                  disabled={running || !targets || needed === null || needed > 0}
                  onClick={() => targets && run(() => gameBackupApi.restore(gameKey, latest.id, targets, true), "restore")}
                >
                  <Icon name="download" size={20} /> {f.restore}
                </button>
              )}
            </div>
          )}
          {latest && !targets && <p className="muted">{f.desktop}</p>}
          {latest && targets && !!needed && <p className="muted">{f.needFiles(needed)}</p>}
        </>
      )}
    </section>
  );
}
