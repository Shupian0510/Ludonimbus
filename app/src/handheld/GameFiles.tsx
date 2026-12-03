// Big screen game page → "Game files" (docs/archive/plan-game-backup.md): back up
// with this game's settings, and restore the newest version to where its
// files were. Where that isn't known, the folder is picked with the big
// screen's file browser, and so are copies of its big files the user has
// already, on this device or in their cloud (GameBackupSources.tsx).
import { useEffect, useState } from "react";
import { type DirListing, errorText } from "../api";
import { nameOf, usePicking } from "../components/GameBackupOutside";
import { Copies, copyTargets, missing, take } from "../components/GameBackupSources";
import { Icon, ProgressBar, Spinner, useUi } from "../components/ui";
import { bytes, dateTime } from "../format";
import { BackupFinished, BackupInfo, BackupJob, BackupRestoreFile, CloudPicked, gameBackupApi, Targets } from "../gameBackupApi";
import { useT } from "../i18n";
import { useTauriEvent } from "../useTauriEvent";
import { Browse } from "./Browse";
import { Dialog } from "./Dialog";
import { Sheet } from "./Sheet";

type Picking = { kind: "program" | "content" } | { kind: "here" | "cloud"; file: BackupRestoreFile };

/** A folder of the user's cloud, for the file browser: "/" is its top. */
async function cloudDir(path: string | null): Promise<DirListing> {
  const dir = (path ?? "").replace(/^\/+/, "");
  const entries = await gameBackupApi.cloudList(dir);
  return {
    path: `/${dir}`,
    parent: dir ? `/${dir.split("/").slice(0, -1).join("/")}` : null,
    entries: entries.map((e) => ({ name: e.name, path: `/${dir ? `${dir}/` : ""}${e.name}`, dir: e.isDir })),
    more: false,
    places: [],
  };
}

export function GameFiles({ gameKey, running }: { gameKey: string; running: boolean }) {
  const t = useT();
  const f = t.handheld.files;
  const ui = useUi();
  const [info, setInfo] = useState<BackupInfo | null>(null);
  const [job, setJob] = useState<BackupJob | null>(null);
  /** A restore's big files, the copies of them the user chose, and whether all are shown. */
  const [files, setFiles] = useState<BackupRestoreFile[] | null>(null);
  const [copies, setCopies] = useState<Copies>({});
  const [all, setAll] = useState(false);
  /** Folders picked here where the restore doesn't know them. */
  const [chosen, setChosen] = useState<{ program?: string; content?: string }>({});
  const [picking, setPicking] = useState<Picking | null>(null);
  /** The big file whose options are open, and what is being waited for. */
  const [options, setOptions] = useState<BackupRestoreFile | null>(null);
  const [waiting, setWaiting] = useState("");
  const match = usePicking();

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
      ? { program: program ?? content ?? "", restoreProgram: d.hasProgram && !d.installedProgram, content: d.hasContent ? content : null, ...copyTargets({}) }
      : null;
  useEffect(() => {
    setFiles(null);
    if (!targets || !latest) return;
    let live = true;
    gameBackupApi.sources(gameKey, latest.id, targets).then(
      (n) => live && setFiles(n),
      () => live && setFiles([]),
    );
    return () => void (live = false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [gameKey, latest?.id, targets?.program, targets?.content]);
  // Another version's files are others.
  useEffect(() => setCopies({}), [gameKey, latest?.id]);
  const needed = files ? missing(files, copies) : [];

  if (!info || !info.hasCloud || (info.notEligible && info.versions.length === 0)) return null;

  const run = async (work: () => Promise<void>, kind: BackupJob["kind"]) => {
    try {
      await work();
      setJob({ kind, phase: "starting", done: 0, total: 0, uploaded: 0, elapsedSecs: 0, target: null });
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  const r = t.gameBackup.restore;
  const o = t.gameBackup.outside;
  const google = info.cloudKind === "googleDrive";
  const compare = (file: BackupRestoreFile, where: "here" | "cloud", text: string, work: () => Promise<CloudPicked>) => {
    setWaiting(text);
    void match.pick(work, ({ picked, found }) => {
      if (picked === 0 && google) return;
      const next = take(copies, found, file.logical, where);
      setCopies(next.copies);
      if (found[file.logical]) ui.toast(o.found(next.taken), "ok");
      else ui.toast(o.notSame(file.name), "bad");
    });
  };
  const fromCloud = (file: BackupRestoreFile) => {
    if (!latest || !targets) return;
    if (google) compare(file, "cloud", o.picking, () => gameBackupApi.restorePick(gameKey, latest.id, targets, file.logical));
    else setPicking({ kind: "cloud", file });
  };
  const fromFolder = (file: BackupRestoreFile, dir: string | null, paths: string[]) =>
    latest &&
    targets &&
    compare(file, "cloud", o.comparing, () => gameBackupApi.restoreMatch(gameKey, latest.id, targets, file.logical, dir, paths));
  const drop = (logical: string) =>
    setCopies((c) => {
      const next = { ...c };
      delete next[logical];
      return next;
    });
  const placeOf = (file: BackupRestoreFile) => {
    const c = copies[file.logical];
    return !c ? r.source[file.source] : nameOf("here" in c ? c.here : c.cloud);
  };
  // Those the user has to choose stay in sight once chosen.
  const shown = (files ?? []).filter((x) => all || x.source === "user");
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
                  disabled={running || !targets || files === null || needed.length > 0}
                  onClick={() => targets && run(() => gameBackupApi.restore(gameKey, latest.id, { ...targets, ...copyTargets(copies) }, true), "restore")}
                >
                  <Icon name="download" size={20} /> {f.restore}
                </button>
              )}
              {latest && files?.some((x) => x.source !== "user") && (
                <button data-nav className={all ? "on" : undefined} title={r.filesHint} onClick={() => setAll(!all)}>
                  <Icon name="file" size={20} /> {r.useOwn}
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
          {latest && targets && shown.length > 0 && (
            <>
              {needed.length > 0 && <p className="muted">{f.provideTitle(needed.length)}</p>}
              <div className="hh-list">
                {shown.map((n) => (
                  <button key={n.logical} data-nav className={`hh-list-row${copies[n.logical] ? " on" : ""}`} onClick={() => setOptions(n)}>
                    <Icon name={copies[n.logical] ? "check" : "file"} size={20} /> {n.name}
                    <span className="muted">
                      {" "}
                      · {bytes(n.size)} · {placeOf(n)}
                    </span>
                  </button>
                ))}
              </div>
            </>
          )}
        </>
      )}
      {options && latest && (
        <Sheet
          title={options.name}
          onClose={() => setOptions(null)}
          items={[
            ...(options.source === "user"
              ? []
              : [{ label: r.source[options.source], on: !copies[options.logical], onPress: () => (drop(options.logical), setOptions(null)) }]),
            ...(["here", "cloud"] as const).map((where) => {
              const c = copies[options.logical];
              const on = !!c && where in c;
              return {
                label: where === "here" ? r.here : r.inCloud,
                sub: on ? placeOf(options) : undefined,
                on,
                onPress: () => {
                  setOptions(null);
                  if (where === "here") setPicking({ kind: "here", file: options });
                  else fromCloud(options);
                },
              };
            }),
            ...(options.attachment
              ? [
                  {
                    label: r.attachment,
                    sub: options.attachment.name,
                    gap: true,
                    onPress: () => void gameBackupApi.openAttachment(gameKey, latest.id, options.logical).catch((e) => ui.toast(errorText(e), "bad")),
                  },
                ]
              : []),
          ]}
        />
      )}
      {picking && "file" in picking && (
        <Browse
          key={picking.kind}
          title={f.provideFile(picking.file.name)}
          mode={picking.kind === "here" ? "file" : "folder"}
          list={picking.kind === "here" ? undefined : cloudDir}
          onCancel={() => setPicking(null)}
          onFile={
            picking.kind === "here"
              ? undefined
              : (p) => {
                  setPicking(null);
                  fromFolder(picking.file, null, [p.replace(/^\/+/, "")]);
                }
          }
          onPick={(p) => {
            setPicking(null);
            if (picking.kind === "cloud") fromFolder(picking.file, p.replace(/^\/+/, ""), []);
            else if (latest && targets) compare(picking.file, "here", r.checking, () => gameBackupApi.restoreHere(gameKey, latest.id, targets, [p]));
          }}
        />
      )}
      {picking && !("file" in picking) && (
        <Browse
          title={picking.kind === "program" ? f.chooseProgram : f.chooseContent}
          mode="folder"
          start={picking.kind === "program" ? d?.programDir : d?.contentDir}
          onCancel={() => setPicking(null)}
          onPick={(p) => {
            setChosen((x) => ({ ...x, [picking.kind]: p }));
            setPicking(null);
          }}
        />
      )}
      {match.picking && (
        <Dialog title={waiting} onClose={match.stop} buttons={[{ b: "b", label: t.handheld.cancel, onPress: match.stop }]}>
          <div className="hh-center">
            <Spinner />
          </div>
        </Dialog>
      )}
    </section>
  );
}
