// Writing into a game's saves only when the user says so, for games that
// don't start through Steam (docs/plan-positioning.md, sections 2 and 6):
// the library's line about games that differ from the cloud, the dialog
// that settles them game by game, and 「全部同步」, which uploads and then
// lists what needs a choice.
import { useState } from "react";
import { api, errorText, seenOf, type GameView, type Outcome, type StatusReport } from "../api";
import { outcomeText } from "../format";
import { msg, useT } from "../i18n";
import { DeviceChip, Pill, When } from "./kit";
import { Button, Hint, Icon, Menu, Modal, useUi } from "./ui";

/** A game's small icon (its artwork's icon, else its first letter). */
export function GameIcon({ game, size = 28 }: { game: GameView; size?: number }) {
  const [failed, setFailed] = useState(false);
  const icon = game.art.icon ?? game.art.cover;
  return icon && !failed ? (
    <img className="game-icon" src={icon} alt="" width={size} height={size} onError={() => setFailed(true)} />
  ) : (
    <span className="game-icon game-icon-letter" style={{ width: size, height: size }}>
      {game.name.slice(0, 1)}
    </span>
  );
}

/**
 * Whether a game needs the user to choose: both sides changed, or the cloud
 * has newer saves of its own line that won't come by themselves (it doesn't
 * start through Steam, `GameView.autoPull`).
 */
export function needsChoice(game: GameView, check?: StatusReport): boolean {
  if (!check || game.running) return false;
  return check.status === "conflict" || check.status === "savesMissing" || (check.status === "cloudNewer" && !game.autoPull);
}

/**
 * The saves here are just an older version of the line, which 「全部取回」 may
 * take without anything here being lost, and without a warning to read
 * first (the Xbox app's containers, a save from a newer game, a game whose
 * saves Steam Cloud keeps).
 */
function plainlyOlder(game: GameView, check: StatusReport): boolean {
  // Saves missing here: taking them back loses nothing either.
  return (check.status === "cloudNewer" || check.status === "savesMissing") && writeNotes(game, check).length === 0 && !!seenOf(check);
}

/** What matters for writing the cloud's saves into `game`: shown on its row, not only behind "?". */
function writeNotes(game: GameView, check: StatusReport): string[] {
  const t = msg();
  return [
    game.xboxContainers ? t.saves.xboxNote : "",
    check.tooNew ? t.saves.tooNew(check.tooNew) : "",
    game.store && game.store.mode !== "managed" ? t.steamCloud.restoreNote : "",
  ].filter(Boolean);
}

/** What identifies the set of differences, so that "Not now" holds until it changes. */
export function differenceKey(list: { game: GameView; check: StatusReport }[]): string {
  return list
    .map(({ game, check }) => `${game.key}:${check.status}:${check.head?.id ?? ""}`)
    .sort()
    .join("|");
}

/** One line in the library: how many games differ from the cloud (their icons), and 「处理」. */
export function DifferBanner({ games, onReview, onDismiss }: { games: GameView[]; onReview: () => void; onDismiss: () => void }) {
  const t = useT();
  return (
    <div className="banner banner-warn join-row">
      <Icon name="cloud" />
      <span className="banner-line">
        {t.policy.differ(games.length)}
        <span className="icon-stack" title={games.map((g) => g.name).join("\n")}>
          {games.slice(0, 5).map((g) => (
            <GameIcon key={g.key} game={g} size={22} />
          ))}
        </span>
      </span>
      <Button small kind="primary" onClick={onReview}>
        {t.policy.review}
      </Button>
      <button className="icon-btn" onClick={onDismiss} title={t.policy.notNow} aria-label={t.policy.notNow}>
        <Icon name="x" size={14} />
      </button>
    </div>
  );
}

/**
 * The games that differ from the cloud, each with 「取回」 and, under
 * "more", 「用本机的」 and 「这台设备单独存」; 「全部取回」 for the ones whose
 * saves here are just an older version. Replacing saves is what this
 * dialog is for, so no further question is asked: what matters for a write
 * is on its row, and what is replaced is kept first and can be undone on
 * the game's page.
 *
 * Each choice carries what its row shows (the cloud's version, the saves
 * here): the backend does it only while that holds. A game leaves the list
 * only once this device really has what was chosen; when the saves changed
 * meanwhile, it is looked at again and stays for another choice.
 */
export function DifferDialog({
  games,
  checks,
  onClose,
  onOpen,
  onChanged,
}: {
  games: GameView[];
  checks: Record<string, StatusReport>;
  onClose: () => void;
  /** Jump to the game's full side-by-side comparison page (especially useful for conflicts). */
  onOpen?: (key: string) => void;
  /** After a game was settled: look at it again. */
  onChanged: (keys: string[]) => Promise<void>;
}) {
  const t = useT();
  const ui = useUi();
  // Settled here; gone from the list before the next check comes back.
  const [done, setDone] = useState<string[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  const rows = games.filter((g) => !done.includes(g.key) && needsChoice(g, checks[g.key]));
  const older = rows.filter((g) => plainlyOlder(g, checks[g.key]));

  /**
   * Run a choice for `g` and say what actually happened. `done` says, from
   * the outcome, whether this device now has what was chosen: only then the
   * game leaves the list.
   */
  const act = async (g: GameView, run: () => Promise<Outcome>, done: (o: Outcome) => string | null) => {
    setBusy(g.key);
    try {
      const o = await run();
      const ok = done(o);
      if (ok) {
        ui.toast(ok, o.kind === "queued" ? "info" : "ok");
        setDone((d) => [...d, g.key]);
      } else {
        // Changed meanwhile, left in the cloud, a conflict, not reached: it stays, looked at again.
        ui.toast(outcomeText(o, g.name), o.kind === "changed" || o.kind === "conflict" ? "warn" : "info");
      }
      await onChanged([g.key]);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setBusy(null);
    }
  };

  /** 「取回」: the cloud's version the row shows replaces the saves here, whatever the game would do by itself. */
  const take = (g: GameView) => {
    const seen = seenOf(checks[g.key]);
    const p = msg().policy;
    return act(
      g,
      () => api.sync(g.key, "cloud", seen),
      // Written here, or the saves here already were it.
      (o) => (o.kind === "pulled" && o.id === seen?.cloud ? p.taken(g.name) : o.kind === "upToDate" ? p.same(g.name) : null),
    );
  };

  /** 「用本机的」: the saves here become the newest version, over the cloud's version the row shows. */
  const keepLocal = (g: GameView) => {
    const p = msg().policy;
    return act(
      g,
      () => api.sync(g.key, "local", seenOf(checks[g.key])),
      (o) => (o.kind === "uploaded" ? p.kept(g.name) : o.kind === "queued" ? p.keptQueued(g.name) : o.kind === "upToDate" ? p.same(g.name) : null),
    );
  };

  const takeAll = async () => {
    for (const g of older) await take(g);
  };

  const row = (g: GameView) => {
    const check = checks[g.key];
    const head = check.head;
    const notes = writeNotes(g, check);
    const isConflict = check.status === "conflict";
    // Nothing to bind a choice to (the check didn't say the cloud's side or the saves here): looked at again first.
    const unbound = !seenOf(check);
    return (
      <div key={g.key} className={`differ-row${isConflict ? " is-conflict" : ""}`}>
        <span className="differ-name">
          <GameIcon game={g} />
          <b title={g.name}>{g.name}</b>
        </span>
        {isConflict ? (
          <Pill tone="warn" icon="warn">
            {t.game.conflictTitle}
          </Pill>
        ) : check.status === "savesMissing" ? (
          <Pill tone="warn" icon="warn">
            {t.format.status.savesMissing}
          </Pill>
        ) : (
          <Pill tone="info" icon="download">
            {t.format.status.cloudNewer}
          </Pill>
        )}
        <span className="differ-facts">
          {head && <DeviceChip name={head.deviceName} />}
          {head && <When at={head.createdAt} />}
        </span>
        <span className="differ-btns">
          {isConflict && onOpen ? (
            <Button small onClick={() => onOpen(g.key)} disabled={!!busy}>
              {t.library.openGame}
            </Button>
          ) : (
            <Button small kind={isConflict ? "secondary" : "primary"} icon="download" onClick={() => take(g)} disabled={!!busy || unbound} title={t.policy.takeTitle}>
              {t.policy.take}
            </Button>
          )}
          <Menu
            title={t.saves.more}
            disabled={!!busy}
            items={[
              ...(isConflict && onOpen ? [{ label: t.policy.take, icon: "download", title: t.policy.takeTitle, disabled: unbound, onClick: () => take(g) }] : []),
              ...(check.localFiles > 0 ? [{ label: t.policy.keepLocal, icon: "upload", title: t.policy.keepLocalTitle, disabled: unbound, onClick: () => keepLocal(g) }] : []),
              {
                label: t.policy.ownLine,
                title: t.policy.ownLineTitle,
                onClick: () => act(g, () => api.useLine(g.key, { kind: "independent" }), (o) => (o.kind === "offline" || o.kind === "conflict" ? null : msg().policy.separate(g.name))),
              },
            ]}
          />
        </span>
        {notes.map((n) => (
          <p key={n} className="differ-note">
            <Icon name="warn" size={14} />
            {n}
          </p>
        ))}
      </div>
    );
  };

  return (
    <Modal
      title={t.policy.dialogTitle}
      onClose={onClose}
      wide
      footer={
        <>
          <Button kind="ghost" onClick={onClose}>
            {t.common.close}
          </Button>
          {older.length > 1 && (
            <Button kind="primary" icon="download" onClick={takeAll} disabled={!!busy} title={t.policy.takeAllTitle}>
              {t.policy.takeAll(older.length)}
            </Button>
          )}
        </>
      }
    >
      <p className="caption">
        <Icon name="shield" size={15} />
        {t.policy.dialogLead} <Hint text={t.policy.dialogHint} />
      </p>
      {rows.length === 0 ? <p className="muted">{t.policy.allDone}</p> : <div className="differ-list">{rows.map(row)}</div>}
    </Modal>
  );
}

/**
 * 「全部同步」 over `games`: each uploads what changed here and writes
 * nothing into its saves; the statuses that come back say which need a
 * choice. `onProgress` is told "3/12" as it goes. Running games are left out.
 */
export async function uploadAll(
  games: GameView[],
  onProgress: (text: string) => void,
): Promise<{ reports: Record<string, StatusReport>; done: number; conflicts: number; failed: string[]; skipped: number }> {
  const todo = games.filter((g) => !g.running);
  const r = { reports: {} as Record<string, StatusReport>, done: 0, conflicts: 0, failed: [] as string[], skipped: games.length - todo.length };
  for (const [i, g] of todo.entries()) {
    onProgress(msg().source.progress(i + 1, todo.length));
    try {
      const { outcome, check } = await api.uploadGame(g.key);
      r.reports[g.key] = check;
      if (outcome.kind === "offline" || outcome.kind === "noCloud") r.failed.push(g.name);
      else if (check.status === "conflict") r.conflicts++;
      else r.done++;
    } catch {
      r.failed.push(g.name);
    }
  }
  return r;
}
