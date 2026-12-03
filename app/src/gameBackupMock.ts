// Browser preview data for game backups and the speed test.
import type {
  BackupExternal,
  BackupFile,
  BackupInfo,
  BackupRestoreFile,
  CloudEntry,
  PartKind,
  PartSummary,
  PreviewPart,
  SpeedPhase,
  SpeedReport,
  VersionSummary,
} from "./gameBackupApi";
import { currentLang } from "./i18n";

const MB = 1024 * 1024;
const GB = 1024 ** 3;

/** Files kept out of the upload, by game; whether the line about old versions was closed. */
const mockExternal: Record<string, { [key in string]: BackupExternal }> = {};
let legacyDismissed = false;

/** The game's big files (Game files → Big files). */
function bigFiles(key: string): BackupFile[] {
  return key === "bloodborne-lantern"
    ? [
        { logical: "{content}/CUSA00900/dvdroot_ps4/main.pkg", path: "D:\\PS4\\CUSA00900\\dvdroot_ps4\\main.pkg", size: 21.1 * GB },
        { logical: "{content}/CUSA00900/eboot.bin", path: "D:\\PS4\\CUSA00900\\eboot.bin", size: 52 * MB },
      ]
    : [{ logical: "{program}/romfs.bin", path: "C:\\Users\\me\\Desktop\\Switch\\fefw-recomp-0.2.7\\romfs.bin", size: 14.6 * GB }];
}

/** The user's cloud, from the top of the drive. */
const mockDrive: Record<string, CloudEntry[]> = {
  "": [
    { name: "Documents", isDir: true, size: 0 },
    { name: "Games", isDir: true, size: 0 },
    { name: "readme.txt", isDir: false, size: 1200 },
  ],
  Games: [
    { name: "PS4", isDir: true, size: 0 },
    { name: "Switch", isDir: true, size: 0 },
  ],
  "Games/PS4": [{ name: "main.pkg", isDir: false, size: 21.1 * GB }],
  "Games/Switch": [
    { name: "Fire Emblem (EU).bin", isDir: false, size: 14.6 * GB },
    { name: "update.nsp", isDir: false, size: 2.1 * GB },
  ],
  Documents: [],
};

const L = (zh: string, en: string) => (currentLang() === "en" ? en : zh);
const delay = <T>(v: T, ms = 300) => new Promise<T>((r) => setTimeout(() => r(v), ms));

function phase(threads: number, mbps: number, objects: number, capped = false): SpeedPhase {
  const bytes = objects * 8 * MB;
  return { threads, bytes, objects, secs: bytes / (mbps * MB), bytesPerSec: mbps * MB, capped, error: null };
}

const speed: SpeedReport = {
  kind: "baiduPan",
  label: "Baidu Netdisk",
  objectBytes: 8 * MB,
  totalBytes: 200 * MB,
  smallWriteMs: 1240,
  smallReadMs: 3900,
  uploadSerial: phase(1, 2.1, 11, true),
  uploadParallel: phase(4, 6.8, 25),
  downloadSerial: phase(1, 0.08, 1, true),
  downloadParallel: phase(4, 0.31, 3, true),
  uploadBps: 6.8 * MB,
  downloadBps: 0.31 * MB,
  verdict: "tooSlow",
  cleanupError: null,
  notes: [
    L(
      "百度网盘非会员下载限速：实测 9 MB 用了约 116 秒（约 80 KB/s），10 GB 的游戏要下载一天半以上。",
      "Baidu Netdisk throttles downloads without membership: 9 MB took about 116 s in a test (about 80 KB/s), so a 10 GB game takes over a day and a half to download.",
    ),
  ],
};

const ago = (h: number) => new Date(Date.now() - h * 3600_000).toISOString();

function part(kind: PartKind, name: string, version: string | null, totalSize: number): PartSummary {
  return { kind, name, version, totalSize, fileCount: 100 };
}

function version(id: string, hoursAgo: number, device: string, components: PartSummary[]): VersionSummary {
  const total = components.reduce((n, c) => n + c.totalSize, 0);
  return {
    format: 2,
    id,
    game: "",
    name: "",
    createdAt: ago(hoursAgo),
    deviceId: "d-1",
    deviceName: device,
    appVersion: "0.6.0",
    components,
    totalSize: total,
    storedSize: total * 0.8,
    newBytes: total * 0.05,
    fileCount: 1832,
    manifestHash: id,
    manifestSize: 40_000,
    comment: "",
  };
}

const fefw = [part("program", "fefw recomp", "0.2.7", 0.18 * GB), part("config", L("设置和 mods", "Settings and mods"), null, 2_000_000)];
const lantern = [
  part("program", "Lantern Engine", "1.4", 0.3 * GB),
  part("content", "Bloodborne", "v1.09", 21.4 * GB),
  part("config", L("设置和 mods", "Settings and mods"), null, 40_000),
];

function info(key: string): BackupInfo {
  const roots: Record<string, string> = {
    "fe-fortunes-weave": "C:\\Users\\me\\Desktop\\Switch\\fefw-recomp-0.2.7",
    "bloodborne-lantern": "C:\\Users\\me\\Desktop\\Switch\\Bloodborne\\BloodbornePC",
  };
  const root = roots[key] ?? "D:\\Games\\Example";
  const versions =
    key === "fe-fortunes-weave"
      ? [version("01JF2", 20, "DESKTOP-MAIN", fefw), version("01JF1", 300, "GPD-Win-Mini", fefw)]
      : key === "bloodborne-lantern"
        ? [version("01JB1", 50, "DESKTOP-MAIN", lantern)]
        : [];
  const missing = key === "bloodborne-lantern";
  return {
    hasCloud: true,
    // "?cloud=quark": a cloud with folders to choose from.
    cloudKind: (new URLSearchParams(location.search).get("cloud") ?? "googleDrive") as BackupInfo["cloudKind"],
    slow: false,
    root,
    rootExists: !missing,
    rootCustom: false,
    exeMissing: missing,
    versions,
    storedBytes: versions.reduce((n, v) => n + v.storedSize, 0),
    keep: 2,
    exclude: [],
    defaultExclude: ["**/*.log", "**/*.dmp", "**/*.tmp", "**/crashdumps/**", "**/shadercache/**", "**/shader_cache/**"],
    skip: [],
    extraContent: [],
    byParts: key !== "celeste",
    notEligible: null,
    programOptional: false,
    withProgram: false,
    external: mockExternal[key] ?? {},
    // An old version that still has the emulator in it.
    legacy: missing && !legacyDismissed ? { versions: ["01JB1"], bytes: 0.3 * GB, canDelete: false } : null,
    job: null,
    pendingRestore: null,
    restore: versions.length
      ? {
          hasProgram: true,
          hasContent: missing,
          programName: versions[0].components[0].name,
          programVersion: versions[0].components[0].version,
          installedProgram: missing ? null : root,
          installedSame: true,
          programDir: missing ? root : root,
          contentDir: missing ? "D:\\PS4" : null,
        }
      : null,
    error: null,
  };
}

export async function gameBackupMock(cmd: string, args: Record<string, unknown>): Promise<unknown> {
  const key = args.key as string;
  switch (cmd) {
    case "speed_test":
      return delay(speed, 2500);
    case "game_backup_info":
      return delay(info(key));
    case "game_backup_preview":
      return delay<PreviewPart[]>(
        (key === "bloodborne-lantern" ? lantern : fefw).map((p) => ({
          kind: p.kind,
          name: p.name,
          version: p.version,
          files: 120,
          bytes: p.totalSize,
          excludedFiles: p.kind === "program" ? 14 : 0,
          excludedBytes: p.kind === "program" ? 2_400_000 : 0,
        })),
        600,
      );
    case "game_backup_resolve_target":
      return delay(args.chosen as string);
    case "game_backup_take_install":
      return delay(false);
    case "game_backup_job":
      return delay(null);
    case "game_backup_pick_file":
      return delay(null);
    case "game_backup_set": {
      const patch = args.patch as { external?: { [key in string]: BackupExternal }; legacyDismissed?: boolean };
      if (patch.external) mockExternal[key] = patch.external;
      if (patch.legacyDismissed) legacyDismissed = true;
      return delay(undefined);
    }
    case "game_backup_files":
      return delay(bigFiles(key), 400);
    case "game_backup_cloud_list":
      return delay(mockDrive[String(args.dir)] ?? [], 350);
    case "game_backup_restore_match":
    case "game_backup_cloud_match": {
      const dir = args.dir as string | null;
      const all = Object.entries(mockDrive).flatMap(([d, list]) => list.filter((e) => !e.isDir).map((e) => ({ path: d ? `${d}/${e.name}` : e.name, size: e.size })));
      const there = all.filter((e) => (dir === null ? (args.paths as string[]).includes(e.path) : !dir || e.path.startsWith(`${dir}/`)));
      const found: Record<string, string> = {};
      for (const f of bigFiles(key)) {
        const hit = there.find((e) => e.size === f.size);
        if (hit) found[f.logical] = hit.path;
      }
      return delay({ picked: there.length, found }, 2000);
    }
    case "game_backup_restore_pick":
    case "game_backup_cloud_pick": {
      const big = bigFiles(key);
      return delay({ picked: 1, found: big.length ? { [big[0].logical]: `1AbCdEfGhIjKlMnOp/${big[0].path.split("\\").pop()!}` } : {} }, 4000);
    }
    case "game_backup_pick_attachment":
      return delay("C:\\Users\\me\\Downloads\\how-to-get-it.txt");
    case "game_backup_sources": {
      // Files kept by checksum alone are asked for.
      const ext = mockExternal[key] ?? {};
      const files = bigFiles(key).map((f): BackupRestoreFile => {
        const x = ext[f.logical];
        return {
          logical: f.logical,
          name: f.path.split("\\").pop()!,
          size: f.size,
          source: !x ? "backup" : x.cloud !== null ? "cloud" : "user",
          cloud: x?.cloud ?? null,
          attachment: x?.attachment ? { id: "1".repeat(64), name: x.attachment.split("\\").pop()!, size: 900 } : null,
        };
      });
      return delay(files.sort((a, b) => Number(b.source === "user") - Number(a.source === "user")));
    }
    case "game_backup_restore_here": {
      // The big screen's file browser names a file; the system's dialog "picks" the right one.
      const paths = (args.paths as string[] | null) ?? [`D:\\Downloads\\${bigFiles(key)[0].path.split("\\").pop()!}`];
      const hit = bigFiles(key).find((f) => paths.some((p) => p.endsWith(f.path.split("\\").pop()!)));
      return delay({ picked: paths.length, found: hit ? { [hit.logical]: paths[0] } : {} }, 1500);
    }
    case "game_backup_open_attachment":
      return delay("C:\\Users\\me\\AppData\\Local\\Temp\\Ludonimbus-attachments\\how-to-get-it.txt");
    default:
      return delay(undefined);
  }
}
