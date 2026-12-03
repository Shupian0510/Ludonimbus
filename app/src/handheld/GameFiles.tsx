// Big screen game page → "Game files" (docs/archive/plan-game-backup.md): back up
// with this game's settings, and restore the newest version to where its
// files were. Where that isn't known, the folder is picked with the big
// screen's file browser, and so are the files that weren't uploaded.
import { Fragment, useEffect, useState } from "react";
import { errorText } from "../api";
import type { BackupNeeded } from "../bindings";
import { Icon, ProgressBar, useUi } from "../components/ui";
import { bytes, dateTime } from "../format";
import { BackupFinished, BackupInfo, BackupJob, gameBackupApi, Targets } from "../gameBackupApi";
import { useT } from "../i18n";
import { useTauriEvent } from "../useTauriEvent";
import { Browse } from "./Browse";

type Picking = { kind: "program" | "content" } | { kind: "file"; logical: string; name: string };

export function GameFiles({ gameKey, running }: { gameKey: string; running: boolean }) {
  const t = useT();
  const f = t.handheld.files;
  const ui = useUi();
  const [info, setInfo] = useState<BackupInfo | null>(null);
  const [job, setJob] = useState<BackupJob | null>(null);
  /** Files a restore needs from the user. */
  const [needed, setNeeded] = useState<BackupNeeded[] | null>(null);
  /** Folders picked here where the restore doesn't know them, and files the user gave. */
  const [chosen, setChosen] = useState<{ program?: string; content?: string }>({});
  const [provided, setProvided] = useState<Record<string, string>>({});
  const [picking, setPicking] = useState<Picking | null>(null);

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

  // Where a restore goes: the program already here (or the folder it was
  // backed up from), the game files' folder from last time, else what was picked.
  const d = info?.restore;
  const latest = info?.versions[0];
  const program = d ? (d.installedProgram ?? d.programDir ?? chosen.program ?? null) : null;
  const content = d ? (d.contentDir ?? chosen.content ?? null) : null;
  const targets: Targets | null =
    d && latest && !(d.hasProgram && !program) && !(d.hasContent && !content)
      ? { program: program ?? content ?? "", restoreProgram: d.hasProgram && !d.installedProgram, content: d.hasContent ? content : null, provided }
      : null;
  const providedKey = JSON.stringify(provided);
  useEffect(() => {
    setNeeded(null);
    if (!targets || !latest) return;
    let live = true;
    gameBackupApi.needs(gameKey, latest.id, targets).then(
      (n) => live && setNeeded(n),
      () => live && setNeeded([]),
    );
    return () => void (live = false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [gameKey, latest?.id, targets?.program, targets?.content, providedKey]);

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
  const missingProgram = !!d && d.hasProgram && !program;
  const missingContent = !!d && d.hasContent && !content;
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
                  disabled={running || !targets || needed === null || needed.length > 0}
                  onClick={() => targets && run(() => gameBackupApi.restore(gameKey, latest.id, targets, true), "restore")}
                >
                  <Icon name="download" size={20} /> {f.restore}
                </button>
              )}
            </div>
          )}
          {latest && (missingProgram || missingContent) && (
            <>
              <p className="muted">{f.chooseWhere}</p>
              <div className="hh-row">
                {missingProgram && (
                  <button data-nav onClick={() => setPicking({ kind: "program" })}>
                    <Icon name="folder" size={20} /> {f.chooseProgram}
                  </button>
                )}
                {missingContent && (
                  <button data-nav onClick={() => setPicking({ kind: "content" })}>
                    <Icon name="folder" size={20} /> {f.chooseContent}
                  </button>
                )}
              </div>
            </>
          )}
          {latest && targets && !!needed?.length && (
            <>
              <p className="muted">{f.provideTitle(needed.length)}</p>
              <div className="hh-list">
                {needed.map((n) => (
                  <Fragment key={n.logical}>
                    <button data-nav className="hh-list-row" onClick={() => setPicking({ kind: "file", logical: n.logical, name: n.name })}>
                      <Icon name="file" size={20} /> {n.name}
                      <span className="muted"> · {bytes(n.size)}</span>
                    </button>
                    {n.attachment && (
                      <button
                        data-nav
                        className="hh-list-row"
                        onClick={() => gameBackupApi.openAttachment(gameKey, latest.id, n.logical).catch((e) => ui.toast(errorText(e), "bad"))}
                      >
                        <Icon name="file" size={20} /> {t.gameBackup.restore.attachment}
                        <span className="muted"> · {n.attachment.name}</span>
                      </button>
                    )}
                  </Fragment>
                ))}
              </div>
            </>
          )}
        </>
      )}
      {picking && (
        <Browse
          title={picking.kind === "file" ? f.provideFile(picking.name) : picking.kind === "program" ? f.chooseProgram : f.chooseContent}
          mode={picking.kind === "file" ? "file" : "folder"}
          start={picking.kind === "program" ? d?.programDir : picking.kind === "content" ? d?.contentDir : null}
          onCancel={() => setPicking(null)}
          onPick={(p) => {
            if (picking.kind === "file") setProvided((x) => ({ ...x, [picking.logical]: p }));
            else setChosen((x) => ({ ...x, [picking.kind]: p }));
            setPicking(null);
          }}
        />
      )}
    </section>
  );
}
