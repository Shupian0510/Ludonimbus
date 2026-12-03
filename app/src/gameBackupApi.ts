// Game backups and the cloud speed test (docs/archive/plan-game-backup.md). Kept apart
// from api.ts so this feature stays in its own files. The types are generated
// from the Rust types (src/bindings, docs/development.md).
import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import { inTauri } from "./api";
import type { BackupFile, BackupInfo, BackupJob, BackupRestoreFile, BackupSettingsPatch, CloudEntry, CloudPicked, PreviewPart, SpeedReport, Targets } from "./bindings";

export type {
  BackupAttachment,
  BackupExternal,
  BackupFile,
  BackupFinished,
  BackupInfo,
  BackupJob,
  BackupLegacy,
  BackupRestoreFile,
  CloudEntry,
  CloudPicked,
  BackupSettingsPatch as SettingsPatch,
  PartKind,
  PartSummary,
  PreviewPart,
  RestoreDefaults,
  SpeedPhase,
  SpeedProgress,
  SpeedReport,
  Targets,
  Verdict,
  VersionSummary,
} from "./bindings";

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (inTauri) return tauriInvoke<T>(cmd, args);
  const { gameBackupMock } = await import("./gameBackupMock");
  return (await gameBackupMock(cmd, args ?? {})) as T;
}

export const gameBackupApi = {
  speedTest: (mb?: number, threads?: number) => invoke<SpeedReport>("speed_test", { mb, threads }),
  speedTestCancel: () => invoke<void>("speed_test_cancel"),
  info: (key: string) => invoke<BackupInfo>("game_backup_info", { key }),
  preview: (key: string) => invoke<PreviewPart[]>("game_backup_preview", { key }),
  set: (key: string, patch: BackupSettingsPatch) => invoke<void>("game_backup_set", { key, patch }),
  start: (key: string) => invoke<void>("game_backup_start", { key }),
  resolveTarget: (chosen: string, original: string) => invoke<string>("game_backup_resolve_target", { chosen, original }),
  restore: (key: string, version: string, targets: Targets, fix: boolean) =>
    invoke<void>("game_backup_restore", { key, version, targets, fix }),
  remove: (key: string, version: string) => invoke<void>("game_backup_delete", { key, version }),
  cancel: (key: string) => invoke<void>("game_backup_cancel", { key }),
  job: (key: string) => invoke<BackupJob | null>("game_backup_job", { key }),
  takeInstall: (key: string) => invoke<boolean>("game_backup_take_install", { key }),
  pickFile: (start?: string | null) => invoke<string | null>("game_backup_pick_file", { start: start ?? null }),
  /** Files kept outside the chunks (docs/archive/plan-game-backup.md, section 10): the candidates, the user's cloud. */
  files: (key: string) => invoke<BackupFile[]>("game_backup_files", { key }),
  cloudList: (dir: string) => invoke<CloudEntry[]>("game_backup_cloud_list", { dir }),
  /** The game's files among `paths` in the cloud or, with `dir`, below it; by content. `cloudCancelLogin` stops it. */
  cloudMatch: (key: string, dir: string | null, paths: string[]) => invoke<CloudPicked>("game_backup_cloud_match", { key, dir, paths }),
  /** Google Drive: the same among files the user picks in the browser (Google's picker). */
  cloudPick: (key: string) => invoke<CloudPicked>("game_backup_cloud_pick", { key }),
  pickAttachment: () => invoke<string | null>("game_backup_pick_attachment"),
  /** A restore's big files and where they come from, those the user has to choose first. */
  sources: (key: string, version: string, targets: Targets) => invoke<BackupRestoreFile[]>("game_backup_sources", { key, version, targets }),
  /** A restore's big files among `paths` on this device (without them, files picked now); by content. `cloudCancelLogin` stops it. */
  restoreHere: (key: string, version: string, targets: Targets, paths: string[] | null) =>
    invoke<CloudPicked>("game_backup_restore_here", { key, version, targets, paths }),
  /** The same in the cloud, among `paths` or, with `dir`, below it. `want`: the file a copy is chosen for. */
  restoreMatch: (key: string, version: string, targets: Targets, want: string | null, dir: string | null, paths: string[]) =>
    invoke<CloudPicked>("game_backup_restore_match", { key, version, targets, want, dir, paths }),
  /** The same in Google Drive, among files picked in the browser. */
  restorePick: (key: string, version: string, targets: Targets, want: string | null) =>
    invoke<CloudPicked>("game_backup_restore_pick", { key, version, targets, want }),
  /** Download an attachment and open it. */
  openAttachment: (key: string, version: string, logical: string) => invoke<string>("game_backup_open_attachment", { key, version, logical }),
  removeVersions: (key: string, versions: string[]) => invoke<void>("game_backup_delete_versions", { key, versions }),
};

/** Baidu Netdisk's download speed without membership (bytes/s; see the plan, 1.2). */
export const BAIDU_FREE_DOWN = 80 * 1024;

/** Seconds to move `bytes` at `bps`, or null when nothing was measured. */
export function etaSecs(bytes: number, bps: number): number | null {
  return bps > 0 ? Math.ceil(bytes / bps) : null;
}
