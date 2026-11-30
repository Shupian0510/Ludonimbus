// 「存档转换」 (docs/ui-design.md, section 3): saves from one version of a game
// into another — most often another store's or the Switch's into the Steam
// version — without adding either to the library. The games with two or
// more versions (in the library, in the cloud, installed here and not added)
// are listed; open one, pick where the saves come from and where they go,
// and the migration screen (Migrate.tsx) shows each file's way and writes.
// What the target had is kept first: in the cloud for a game in the library,
// on this PC for one outside it. Below: the conversions into games outside
// the library, each of which can be taken back.
import { useCallback, useEffect, useMemo, useState } from "react";
import "../convert.css";
import { api, errorText, type KeptConversion, type OtherInstall, type Overview, type SnapshotSummary } from "../api";
import { currentLang, msg, useT } from "../i18n";
import { cardsOf, Cover } from "./Library";
import { MigrateDialog, type MigrateFrom } from "./Migrate";
import { type Member, storeName, variantLabel } from "./SaveLibrary";
import { DeviceChip, When } from "./kit";
import { Button, Empty, focusAnchor, Hint, Icon, Skeleton, useUi } from "./ui";

/** One version of a game on this page: in the library (here or only in the cloud), or installed here and not added. */
interface Version {
  id: string;
  label: string;
  logo: string | null;
  /** On this PC: its saves now can be read, and it can be written into. */
  here: boolean;
  member?: Member;
  install?: OtherInstall;
}

interface Group {
  key: string;
  name: string;
  cover: string | null;
  versions: Version[];
}

const memberVersion = (m: Member): Version => ({ id: `m:${m.key}`, label: variantLabel(m), logo: m.source.logo, here: !!m.game, member: m });
const installVersion = (i: OtherInstall): Version => ({ id: `i:${i.id}`, label: storeName(i), logo: i.logo, here: true, install: i });

/** Where saves go by default: a version installed here and not added (most often Steam's), else one in the library on this PC. */
function defaultTarget(g: Group): Version | undefined {
  const outside = g.versions.filter((v) => v.install);
  return outside.find((v) => v.install?.store === "steam") ?? outside[0] ?? g.versions.find((v) => v.member?.game?.store) ?? g.versions.find((v) => v.here);
}

/** Where they come from by default: the version played last of the others (the cloud's count by their time there). */
function defaultSource(g: Group, target: Version | undefined): Version | undefined {
  const played = (v: Version) => {
    const at = v.member ? (v.member.game ?? v.member.cloud)?.lastPlayed?.at : null;
    return at ? Date.parse(at) : 0;
  };
  return g.versions.filter((v) => v.id !== target?.id).sort((a, b) => played(b) - played(a))[0];
}

/** A version as a choice: its logo or name, where its saves are. */
function Choice({ v, on, onPick, snap, disabled }: { v: Version; on: boolean; onPick: () => void; snap?: SnapshotSummary | null; disabled?: boolean }) {
  const t = useT();
  const c = t.convert;
  return (
    <button type="button" role="radio" aria-checked={on} className={`chip cv-choice${on ? " on" : ""}`} onClick={onPick} disabled={disabled}>
      {v.logo && <img className="src-logo" src={v.logo} alt="" width={15} height={15} />}
      <b>{v.label}</b>
      <span className="cv-where">
        {v.install ? c.notAdded : v.here ? c.here : c.inCloud}
        {snap && (
          <>
            {" · "}
            <When at={snap.createdAt} />
          </>
        )}
      </span>
    </button>
  );
}

export function Convert({ overview, onChanged }: { overview: Overview; onChanged: (keys: string[]) => Promise<void> }) {
  const t = useT();
  const c = t.convert;
  const ui = useUi();
  const [installs, setInstalls] = useState<OtherInstall[] | null>(null);
  const [kept, setKept] = useState<KeptConversion[]>([]);
  const [query, setQuery] = useState("");
  const [open, setOpen] = useState<string | null>(null);
  const [fromId, setFromId] = useState<string | null>(null);
  const [toId, setToId] = useState<string | null>(null);
  // The newest save in the cloud of each version only there (what is read from it).
  const [latest, setLatest] = useState<Record<string, SnapshotSummary | null>>({});
  const [dialog, setDialog] = useState<{ from: MigrateFrom; target?: string; targetInstall?: string; outside: OtherInstall[] } | null>(null);

  const loadInstalls = useCallback(() => {
    api.otherInstalls(null).then(setInstalls, () => setInstalls([]));
  }, []);
  const loadKept = useCallback(() => {
    api.keptConversions().then(setKept, () => setKept([]));
  }, []);
  useEffect(() => {
    loadInstalls();
    loadKept();
  }, [loadInstalls, loadKept, overview.games.length]);

  const groups = useMemo(() => {
    if (!installs) return null;
    const out: Group[] = [];
    for (const card of cardsOf(overview)) {
      const fam = card.main.family;
      const outside = installs.filter((i) => i.family === fam);
      // Saves only in the cloud that were made on the platform of a version on
      // this PC are that version's (they go back with 「导入」 or 「从云端恢复」):
      // nothing to convert. Only a version of another platform is.
      const platformsHere = new Set([...outside.map((i) => i.store), ...card.members.flatMap((m) => (m.game?.installedBy ? [m.game.installedBy] : []))]);
      const members = card.members.filter((m) => m.game || !m.cloud?.installedBy || !platformsHere.has(m.cloud.installedBy));
      const versions = [...members.map(memberVersion), ...outside.map(installVersion)];
      if (versions.length >= 2 && versions.some((v) => v.here)) out.push({ key: `f:${fam}`, name: card.name, cover: (card.main.game ?? card.main.cloud)?.art.cover ?? null, versions });
    }
    // Versions of a game that isn't in the library at all: installs that share an id.
    const loose = new Map<string, OtherInstall[]>();
    for (const i of installs.filter((x) => !x.family)) loose.set(i.group, [...(loose.get(i.group) ?? []), i]);
    for (const [group, list] of loose) if (list.length >= 2) out.push({ key: `g:${group}`, name: list[0].name, cover: null, versions: list.map(installVersion) });
    const lang = currentLang();
    return out.sort((a, b) => a.name.localeCompare(b.name, lang));
  }, [installs, overview]);

  const q = query.trim().toLowerCase();
  const shown = (groups ?? []).filter((g) => !q || g.name.toLowerCase().includes(q));
  const group = shown.find((g) => g.key === open) ?? null;
  const from = group?.versions.find((v) => v.id === fromId);
  const to = group?.versions.find((v) => v.id === toId);

  /** Open a game: its default way (another version's saves into the one here, Steam's first), and the cloud's newest saves read. */
  const openGroup = (g: Group) => {
    if (open === g.key) return setOpen(null);
    const target = defaultTarget(g);
    setOpen(g.key);
    setToId(target?.id ?? null);
    setFromId(defaultSource(g, target)?.id ?? null);
    for (const v of g.versions) {
      const key = v.member?.key;
      if (!key || v.member?.game || key in latest) continue;
      api.snapshots(key).then(
        (l) => setLatest((o) => ({ ...o, [key]: l.snapshots.find((s) => s.id === l.headId && !s.incomplete) ?? l.snapshots.find((s) => !s.incomplete) ?? null })),
        () => setLatest((o) => ({ ...o, [key]: null })),
      );
    }
  };

  const fromSnap = (v: Version | undefined) => (v?.member && !v.member.game ? latest[v.member.key] : undefined);
  /** A version only in the cloud can be read once its newest save is known. */
  const readable = (v: Version) => v.here || !!fromSnap(v);

  /**
   * Both rows list every version (「到」: the ones on this PC). Picking in one
   * row the version the other has turns the way round, so a game with two
   * versions here goes either way (Xbox → Steam, Steam → Xbox).
   */
  const pickFrom = (g: Group, id: string) => {
    if (id === toId) {
      const back = g.versions.find((v) => v.id === fromId && v.here);
      setToId(back?.id ?? g.versions.find((v) => v.here && v.id !== id)?.id ?? null);
    }
    setFromId(id);
  };
  const pickTo = (g: Group, id: string) => {
    if (id === fromId) setFromId(toId ?? g.versions.find((v) => v.id !== id)?.id ?? null);
    setToId(id);
  };
  /** 「对调」: from becomes to, when the one it came from is on this PC and the other can be read. */
  const canSwap = !!from && !!to && from.here && readable(to);
  const swap = () => {
    if (!canSwap) return;
    setFromId(to!.id);
    setToId(from!.id);
  };

  const start = () => {
    if (!group || !from || !to) return;
    const snap = fromSnap(from);
    const f: MigrateFrom = from.install ? { key: "", snapshot: null, install: from.install.id } : { key: from.member!.key, snapshot: snap ?? null };
    setDialog({ from: f, target: to.member?.key, targetInstall: to.install?.id, outside: group.versions.flatMap((v) => (v.install ? [v.install] : [])) });
  };

  const undo = async (k: KeptConversion) => {
    const ok = await ui.confirm({ title: c.undoTitle(k.name), text: c.undoText, confirm: c.undo, danger: true, anchor: focusAnchor() });
    if (!ok) return;
    try {
      const name = await api.undoConversion(k.id);
      ui.toast(msg().convert.undoDone(name), "ok");
      loadKept();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  return (
    <div className="page cv">
      <header className="page-head">
        <div>
          <h1>
            {c.title} <Hint text={c.hint} />
          </h1>
          <div className="page-sub-row">
            <span className="muted">{groups ? c.subtitle(groups.length) : t.common.loading}</span>
          </div>
        </div>
        {groups && groups.length > 0 && (
          <div className="head-actions">
            <div className="search">
              <Icon name="search" size={16} />
              <input placeholder={c.search} value={query} onChange={(e) => setQuery(e.target.value)} />
            </div>
          </div>
        )}
      </header>

      {!groups ? (
        <Skeleton count={4} />
      ) : groups.length === 0 ? (
        <Empty icon="transfer" title={c.emptyTitle}>
          <p className="muted">{c.emptyText}</p>
        </Empty>
      ) : (
        <div className="cv-list">
          {shown.map((g) => {
            const isOpen = g.key === open;
            return (
              <section key={g.key} className={`panel cv-game${isOpen ? " open" : ""}`}>
                <button type="button" className="cv-head" onClick={() => openGroup(g)} aria-expanded={isOpen}>
                  <span className="sync-thumb">
                    <Cover name={g.name} cover={g.cover} />
                  </span>
                  <span className="cv-name">
                    <b title={g.name}>{g.name}</b>
                    <span className="cv-marks">
                      {g.versions.map((v) => (
                        <span key={v.id} className={`mark${v.here ? "" : " off"}`} title={`${v.label} · ${v.install ? c.notAdded : v.here ? c.here : c.inCloud}`}>
                          {v.logo ? <img className="src-logo" src={v.logo} alt="" width={14} height={14} /> : v.label}
                        </span>
                      ))}
                    </span>
                  </span>
                  <span className="cv-count muted small">{c.versions(g.versions.length)}</span>
                  <Icon name={isOpen ? "down" : "chevron"} size={16} />
                </button>
                {isOpen && (
                  <div className="cv-body">
                    <div className="cv-step">
                      <span className="cv-label">{c.from}</span>
                      <div className="cv-choices" role="radiogroup" aria-label={c.from}>
                        {g.versions.map((v) => (
                          <Choice key={v.id} v={v} on={v.id === fromId} snap={fromSnap(v)} disabled={!readable(v)} onPick={() => pickFrom(g, v.id)} />
                        ))}
                      </div>
                      <button type="button" className="icon-btn cv-swap" onClick={swap} disabled={!canSwap} title={c.swap} aria-label={c.swap}>
                        <Icon name="swap" size={16} />
                      </button>
                    </div>
                    <div className="cv-step">
                      <span className="cv-label">{c.to}</span>
                      <div className="cv-choices" role="radiogroup" aria-label={c.to}>
                        {g.versions
                          .filter((v) => v.here)
                          .map((v) => (
                            <Choice key={v.id} v={v} on={v.id === toId} onPick={() => pickTo(g, v.id)} />
                          ))}
                      </div>
                    </div>
                    <div className="cv-foot">
                      <span className="caption">
                        <Icon name="shield" size={14} />
                        {c.keepNote}
                      </span>
                      <Button kind="primary" icon="transfer" disabled={!from || !to || !readable(from)} onClick={start}>
                        {c.go}
                      </Button>
                    </div>
                  </div>
                )}
              </section>
            );
          })}
          {shown.length === 0 && <p className="muted small">{c.noMatch}</p>}
        </div>
      )}

      {kept.length > 0 && (
        <section className="cv-recent">
          <h2>
            {c.recent} <Hint text={c.recentHint} />
          </h2>
          {kept.map((k) => (
            <div key={k.id} className={`cv-kept${k.undone ? " undone" : ""}`}>
              <Icon name="transfer" size={15} />
              <span className="cv-kept-name">
                <b>{k.name}</b>
                <span className="muted small">{c.keptFrom(k.from)}</span>
              </span>
              <DeviceChip name={overview.deviceName} here />
              <When at={k.at} />
              {k.undone ? (
                <span className="muted small">{c.undone}</span>
              ) : (
                <Button small icon="restore" onClick={() => undo(k)}>
                  {c.undo}
                </Button>
              )}
            </div>
          ))}
        </section>
      )}

      {dialog && (
        <MigrateDialog
          overview={overview}
          from={dialog.from}
          target={dialog.target}
          targetInstall={dialog.targetInstall}
          outside={dialog.outside}
          home=""
          onClose={() => setDialog(null)}
          onDone={async (key) => {
            setDialog(null);
            await onChanged([key]);
          }}
          onChanged={async () => {
            await onChanged([]);
          }}
          onConverted={async () => {
            setDialog(null);
            loadKept();
            loadInstalls();
          }}
        />
      )}
    </div>
  );
}
