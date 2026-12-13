// Big screen: 存档转换 (the desktop's Convert.tsx, the same games and the
// same rules about which versions fit): a game's saves from one version into
// another, most often another store's or the Switch's into the Steam version,
// without adding either to the library. A on a game opens it: 「从」 and 「到」
// are rows of its versions (picking in one turns the other round when it has
// to), then 转换… shows where the files go and writes them. What the target
// had is kept first; the conversions into games outside the library can be
// taken back at the bottom.
import { useEffect, useRef, useState } from "react";
import { api, errorText, type KeptConversion, type MigrationRequest, type Overview, type SnapshotSummary, type TransferPlan } from "../api";
import { cloudKey, defaultSource, defaultTarget, findVersion, fits, type Group, useConvertible, type Version, versionOfMark, whereOf } from "../components/Convert";
import { blockerText } from "../components/Migrate";
import { canSyncNow } from "../components/SyncRow";
import { When } from "../components/kit";
import { Icon, Spinner, useUi } from "../components/ui";
import { outcomeText } from "../format";
import { msg, useT } from "../i18n";
import { Browse } from "./Browse";
import { Dialog } from "./Dialog";
import { Keyboard } from "./Keyboard";
import { focusFirst, Hints, useButtons } from "./nav";
import { useAsk } from "./Sheet";

/**
 * `into`: opened from this version's settings, where its 「同步」 switches
 * lead here from another version (`other`), to bring that one's progress
 * into it; B then goes back there, and so does a conversion into it.
 */
export function ConvertPage({ overview, into, other, onSection, onBack, onChanged }: { overview: Overview; into?: string; other?: string; onSection: (d: number) => void; onBack: () => void; onChanged: () => Promise<void> }) {
  const t = useT();
  const c = t.convert;
  const h = t.handheld;
  const ui = useUi();
  const { ask, dialog } = useAsk();
  const { groups, load: loadInstalls } = useConvertible(overview, other);
  const [kept, setKept] = useState<KeptConversion[]>([]);
  const undoable = kept.filter((k) => !k.undone);
  const [query, setQuery] = useState("");
  const [typing, setTyping] = useState(false);
  const [open, setOpen] = useState<string | null>(null);
  const [fromId, setFromId] = useState<string | null>(null);
  const [toId, setToId] = useState<string | null>(null);
  // The newest save in the cloud of each version only there (what is read from it).
  const [latest, setLatest] = useState<Record<string, SnapshotSummary | null>>({});
  const [running, setRunning] = useState<{ request: MigrationRequest; from: Version; to: Version } | null>(null);

  const loadKept = () => void api.keptConversions().then(setKept, () => setKept([]));
  useEffect(loadKept, [overview.games.length]);
  const load = () => {
    loadInstalls();
    loadKept();
  };
  const q = query.trim().toLowerCase();
  const shown = (groups ?? []).filter((g) => !q || g.name.toLowerCase().includes(q));
  const group = shown.find((g) => g.key === open) ?? null;
  const came = !!group && group === findVersion(groups, into)[0];
  const from = group?.versions.find((v) => v.id === fromId);
  const to = group?.versions.find((v) => v.id === toId);
  useEffect(() => {
    const id = requestAnimationFrame(focusFirst);
    return () => cancelAnimationFrame(id);
  }, [open, groups === null]);
  useButtons(
    group ? { b: () => (came ? onBack() : setOpen(null)) } : { b: () => (query ? setQuery("") : onBack()), y: () => setTyping(true), lb: () => onSection(-1), rb: () => onSection(1) },
  );

  /** A version only in the cloud: its newest save read, to take from. */
  const need = (v: Version) => {
    const key = cloudKey(v);
    if (!key || key in latest) return;
    api.newestToConvert(key).then(
      (s) => setLatest((o) => ({ ...o, [key]: s })),
      () => setLatest((o) => ({ ...o, [key]: null })),
    );
  };
  const fromSnap = (v: Version | undefined) => latest[cloudKey(v) ?? ""];
  const readable = (v: Version) => v.here || !!fromSnap(v);

  /** A game: another version's saves (`source`'s, when they can go there) into `target` (by default the one here, Steam's first). */
  const openGroup = (g: Group, target = defaultTarget(g), source?: Version) => {
    setOpen(g.key);
    setToId(target?.id ?? null);
    setFromId((source && target && fits(source, target) ? source : defaultSource(g, target))?.id ?? null);
    g.versions.forEach(need);
  };
  // Opened from a version's settings: on its game, once the list is read.
  const wanted = useRef(into);
  useEffect(() => {
    // Versions that were listed later than the game was opened.
    groups?.find((x) => x.key === open)?.versions.forEach(need);
    const [g, v] = findVersion(groups, wanted.current);
    if (!g) return;
    wanted.current = undefined;
    openGroup(g, v, versionOfMark(g, other));
  }, [groups]);
  // Picking in one row the version the other has turns the way round; one that doesn't fit gives way to one that does.
  const pickFrom = (g: Group, v: Version) => {
    let target = v.id === toId ? g.versions.find((x) => x.id === fromId && x.here) : to;
    if (!target || !fits(v, target)) target = defaultTarget(g, v);
    setFromId(v.id);
    setToId(target?.id ?? null);
  };
  const pickTo = (g: Group, v: Version) => {
    let source = v.id === fromId ? to : from;
    if (!source || !fits(source, v)) source = defaultSource(g, v);
    setToId(v.id);
    setFromId(source?.id ?? null);
  };

  const begin = () => {
    if (!from || !to) return;
    const snap = fromSnap(from);
    const source = from.install ? { key: "", snapshot: null, install: from.install.id } : { key: from.player?.key ?? from.member!.key, snapshot: snap?.id ?? null };
    const request: MigrationRequest = to.install ? { from: source, target: "", targetInstall: to.install.id, base: null, picks: [] } : { from: source, target: to.member!.key, base: null, picks: [] };
    setRunning({ request, from, to });
  };

  const undo = async (k: KeptConversion) => {
    if (!(await ask({ title: c.undoTitle(k.name), text: c.undoText, confirm: c.undo }))) return;
    try {
      await api.undoConversion(k.id);
      ui.toast(msg().convert.undoDone(k.name), "ok");
      load();
      await onChanged();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  if (group) {
    const targets = group.versions.filter((v) => v.here);
    const ready = !!from && !!to && readable(from);
    return (
      <>
        <main className="hh-main">
          <h2 className="hh-sub-title">{group.name}</h2>
          <section>
            <h3>{c.from}</h3>
            <div className="hh-row hh-cv-row">
              {/* While its newest save is read the button can't be pressed yet: the highlight starts on the one picked, where A changes nothing. */}
              {group.versions.map((v) => (
                <VersionChip key={v.id} v={v} on={v.id === fromId} first={!ready && v.id === fromId} snap={fromSnap(v)} disabled={!v.here && fromSnap(v) === null} onPick={() => pickFrom(group, v)} />
              ))}
            </div>
          </section>
          <section>
            <h3>{c.to}</h3>
            <div className="hh-row hh-cv-row">
              {targets.map((v) => (
                <VersionChip key={v.id} v={v} on={v.id === toId} onPick={() => pickTo(group, v)} />
              ))}
            </div>
          </section>
          <p className="hh-caption">
            <Icon name="shield" size={20} />
            {c.keepNote}
          </p>
          <div className="hh-acts">
            <button data-nav data-autofocus className="primary" disabled={!ready} onClick={begin}>
              <Icon name="transfer" size={22} /> {c.go}
            </button>
          </div>
        </main>
        <Hints
          items={[
            ["a", h.select],
            ["b", h.back],
          ]}
        />
        {running && (
          <ConvertRun
            {...running}
            onClose={() => setRunning(null)}
            onDone={async () => {
              // Back to the settings it was asked for in, where the two can be synced now.
              const back = !!into && running.to.member?.key === into;
              setRunning(null);
              setOpen(null);
              load();
              await onChanged();
              if (back) onBack();
            }}
          />
        )}
        {dialog}
      </>
    );
  }

  return (
    <>
      <main className="hh-main">
        <h2 className="hh-sub-title">
          {c.title}
          {groups && <span className="chip-count">{groups.length}</span>}
          {query && <span className="muted"> · {h.searching(query)}</span>}
        </h2>
        <p className="muted">{c.hint}</p>
        {!groups && <Spinner />}
        {groups && groups.length === 0 && (
          <section>
            <h3>{c.emptyTitle}</h3>
            <p className="muted">{c.emptyText}</p>
          </section>
        )}
        <div className="hh-list">
          {shown.map((g, i) => (
            <button key={g.key} data-nav data-autofocus={i === 0 || undefined} className="hh-list-row hh-cv-game" onClick={() => openGroup(g)}>
              {g.cover ? <img src={g.cover} alt="" /> : <span className="hh-cv-nocover" />}
              <span className="hh-grow">
                <b>{g.name}</b>
                <small className="muted">{g.versions.map((v) => v.label).join(" · ")}</small>
              </span>
              <span className="muted">{c.versions(g.versions.length)}</span>
            </button>
          ))}
          {groups && groups.length > 0 && shown.length === 0 && <p className="muted">{c.noMatch}</p>}
        </div>
        {undoable.length > 0 && (
          <section>
            <h3>{c.recent}</h3>
            <p className="muted">{c.recentHint}</p>
            <div className="hh-list">
              {undoable.map((k) => (
                <button key={k.id} data-nav className="hh-list-row" onClick={() => void undo(k)}>
                  <Icon name="restore" size={22} />
                  <span className="hh-grow">
                    <b>{k.name}</b> <span className="muted">{c.keptFrom(k.from)}</span>
                  </span>
                  <span className="muted">
                    <When at={k.at} /> · {c.undo}
                  </span>
                </button>
              ))}
            </div>
          </section>
        )}
      </main>
      <Hints
        items={[
          ["a", h.open],
          ["y", h.search],
          ["b", query ? h.clearSearch : h.back],
        ]}
      />
      {typing && (
        <Keyboard
          title={c.search}
          value={query}
          onChange={setQuery}
          onDone={(v) => {
            setQuery(v);
            setTyping(false);
          }}
          onCancel={() => setTyping(false)}
        />
      )}
      {dialog}
    </>
  );
}

/** A version as a choice: its logo, which it is, where its saves are (and when the cloud's newest is from). */
function VersionChip({ v, on, first, onPick, snap, disabled }: { v: Version; on: boolean; first?: boolean; onPick: () => void; snap?: SnapshotSummary | null; disabled?: boolean }) {
  const c = useT().convert;
  return (
    <button data-nav data-autofocus={first || undefined} className={`hh-chip hh-cv-chip${on ? " on" : ""}`} role="radio" aria-checked={on} disabled={disabled} onClick={onPick}>
      {v.logo ? <img className="src-logo" src={v.logo} alt="" width={22} height={22} /> : <Icon name="gamepad" size={20} />}
      <b>{v.label}</b>
      <small className="muted">
        {whereOf(v, c)}
        {snap && (
          <>
            {" · "}
            <When at={snap.createdAt} />
          </>
        )}
      </small>
    </button>
  );
}

/** What a migration plan says before it is written: how the files go, what stops it, what matched, that it can be undone. */
export function PlanNotes({ plan, outside }: { plan: TransferPlan; /** The target isn't in the library: what it had is kept on this PC. */ outside?: boolean }) {
  const t = useT();
  const s = t.savelib;
  return (
    <>
      {plan.conversion ? (
        <p className={plan.conversion.dropped.length ? "hh-warn" : "muted"}>
          {plan.conversion.dropped.length ? s.convertedDropped(plan.conversion.from, plan.conversion.to, plan.conversion.dropped.join("、")) : s.converted(plan.conversion.from, plan.conversion.to)}
        </p>
      ) : plan.needsSave ? null : (
        <p className="muted">{plan.same ? s.modeSame : plan.toXbox ? s.modeToXbox : plan.fromXbox ? s.modeFromXbox(plan.xboxRule) : s.modeFiles}</p>
      )}
      {plan.tooNew && <p className="hh-warn">{s.tooNew(plan.sourceVersion ?? "", plan.targetVersion ?? "")}</p>}
      {plan.toXbox && <p className="hh-warn">{s.xboxSteps}</p>}
      {plan.blockers.map((b) => (
        <p key={b.kind} className="hh-warn">
          {blockerText(b)}
        </p>
      ))}
      {!plan.needsFolder && !plan.needsSave && <p className="muted">{s.matched(plan.matched, plan.items.length)}</p>}
      {!plan.same && !plan.needsFolder && plan.matched === 0 && plan.items.length > 0 && <p className="hh-warn">{s.noneMatched}</p>}
      {plan.left.length > 0 && <p className="hh-warn">{t.migration.leftToggle(plan.left.length)}</p>}
      {!plan.needsSave && <p className="muted small">{outside ? t.convert.keepNote : s.safe}</p>}
    </>
  );
}

/** The plan from one version to the other, then the write; a target that needs its folder picked gets the file browser. */
function ConvertRun({ request, from, to, onClose, onDone }: { request: MigrationRequest; from: Version; to: Version; onClose: () => void; onDone: () => Promise<void> }) {
  const t = useT();
  const h = t.handheld;
  const ui = useUi();
  const [base, setBase] = useState<string | null>(null);
  const [plan, setPlan] = useState<TransferPlan | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [picking, setPicking] = useState(false);
  const [busy, setBusy] = useState(false);
  const req = { ...request, base };
  useEffect(() => {
    setPlan(null);
    setError(null);
    api.migrationPlan(req).then(setPlan, (e) => setError(errorText(e)));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [base]);
  const run = async () => {
    setBusy(true);
    try {
      const r = await api.migrationRun(req);
      if (r.failed || !r.outcome) return ui.toast(r.failed?.reason ?? msg().migration.blocker.nothing, "bad");
      const o = r.outcome;
      const done = o.kind === "uploaded" || o.kind === "pulled" || o.kind === "queued" ? msg().handheld.applyDone(`${to.name} · ${to.label}`) : outcomeText(o, to.name);
      // Converted from one format to the other: from now on the two versions can be synced.
      const canSync = !!plan?.conversion && !!to.member?.game && (await canSyncNow(to.member.key));
      if (canSync) ui.note(`${done}\n${msg().handheld.canSync}`);
      else ui.toast(done, "ok");
      await onDone();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };
  if (picking) return <Browse title={h.convertFolder} mode="folder" onCancel={() => setPicking(false)} onPick={(p) => (setPicking(false), setBase(p))} />;
  const blocked = !plan || plan.blockers.length > 0 || (plan.needsFolder && !base);
  return (
    <Dialog
      title={`${from.label} → ${to.label}`}
      onClose={onClose}
      buttons={[
        { b: "a", label: plan ? h.applyConfirm(plan.items.length) : h.apply, onPress: () => void run(), disabled: blocked || busy },
        ...(plan?.needsFolder ? [{ b: "x" as const, label: base ? h.convertFolderChange : h.convertFolder, onPress: () => setPicking(true) }] : []),
        { b: "b", label: h.cancel, onPress: onClose },
      ]}
    >
      <p>
        <b>{to.name}</b>
      </p>
      {base && <p className="hh-path">{base}</p>}
      {error && <p className="hh-error">{error}</p>}
      {!plan && !error && <p className="muted">{h.planning}</p>}
      {plan && <PlanNotes plan={plan} outside={!!to.install} />}
    </Dialog>
  );
}
