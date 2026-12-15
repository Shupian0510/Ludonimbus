// The cloud's games that turn out to be installed on this PC (docs/ui-design.md,
// section 3): one line in the library the first time they are seen, the list
// it opens, where they are ticked and imported together, and how far each one
// is while they come (importRun.ts). The same progress is on the grey card's
// 「导入」, the cloud game's page and the first-run guide.
import { useState } from "react";
import type { ImportProgress, ImportStep } from "../api";
import type { CloudMatch } from "../cloudImport";
import { bytes } from "../format";
import { type ImportRequest, type ImportRow, useImportRows } from "../importRun";
import { importShare, isEnd } from "../importShare";
import { msg, useT } from "../i18n";
import { Cover } from "./Library";
import { PlatformLogo, usePlatforms } from "./Platforms";
import { Button, Hint, Icon, Modal, ProgressBar, Spinner, Tick } from "./ui";

/** The library's line: how many of the cloud's games are installed here, 〔导入…〕 and ✕. */
export function CloudFoundLine({ count, onReview, onDismiss }: { count: number; onReview: () => void; onDismiss: () => void }) {
  const t = useT();
  const c = t.cloudFound;
  return (
    <div className="banner banner-info">
      <Icon name="download" />
      <span>
        {c.line(count)} <Hint text={c.lineHint} />
      </span>
      <Button small kind="primary" onClick={onReview}>
        {c.review}
      </Button>
      <button className="icon-btn" onClick={onDismiss} title={t.policy.notNow} aria-label={t.policy.notNow}>
        <Icon name="x" size={14} />
      </button>
    </div>
  );
}

/** The library's line while games come in the background: how many are done, how far, 〔查看〕. */
export function ImportLine({ keys, onOpen }: { keys: string[]; onOpen: () => void }) {
  const c = useT().cloudFound;
  const all = useImportRows();
  const rows = keys.flatMap((k) => (all[k] ? [all[k]] : []));
  const { done, share } = importShare(rows);
  return (
    <div className="banner banner-info">
      <Spinner />
      <span className="banner-line">
        {c.running(done, rows.length)}
        <span className="cf-linebar">
          <ProgressBar value={share} title={c.running(done, rows.length)} />
        </span>
      </span>
      <Button small onClick={onOpen}>
        {c.view}
      </Button>
    </div>
  );
}

/** How far a game is, in a word or two (a button's text while it works). */
export function importText(s: ImportStep): string {
  const c = msg().cloudFound.step;
  switch (s.kind) {
    case "downloading":
      return s.total > 0 ? c.downloading(bytes(s.done), bytes(s.total)) : c.checking;
    case "failed":
      return c.failed;
    default:
      return c[s.kind];
  }
}

/** How far a game is: working with a spinner or a bar, then how it ended. 「对比」 opens the page of one with other progress here. */
export function ImportState({ row, onOpen }: { row: ImportRow; onOpen?: (key: string) => void }) {
  const t = useT();
  const c = t.cloudFound;
  const s = row.step;
  const text = importText(s);
  if (s.kind === "waiting") return <span className="cf-state muted small">{text}</span>;
  if (s.kind === "downloading" && s.total > 0) {
    return (
      <span className="cf-state">
        <span className="muted small cf-bytes">{text}</span>
        <ProgressBar value={s.done / s.total} title={text} />
      </span>
    );
  }
  if (!isEnd(s)) {
    return (
      <span className="cf-state muted small">
        <Spinner /> {text}
      </span>
    );
  }
  if (s.kind === "failed") {
    return (
      <span className="cf-state bad small" title={s.message}>
        <Icon name="warn" size={15} /> {text} <Hint text={s.message} />
      </span>
    );
  }
  if (s.kind === "compare") {
    return (
      <span className="cf-state warn small">
        <Icon name="warn" size={15} /> {text}
        {onOpen && row.added ? (
          <Button small onClick={() => onOpen(row.added!)} title={c.compareHint}>
            {c.compare}
          </Button>
        ) : (
          <Hint text={c.compareHint} />
        )}
      </span>
    );
  }
  return (
    <span className="cf-state ok small">
      <Icon name="check" size={15} /> {text}
    </span>
  );
}

/** How an import ended, in one line (a toast, the end of the list). */
export function importSummary(ends: Pick<ImportProgress, "added" | "step">[]): { text: string; tone: "ok" | "info" | "warn" | "bad" } {
  const of = (...kinds: ImportStep["kind"][]) => ends.filter((p) => kinds.includes(p.step.kind)).length;
  const failed = of("failed");
  const compare = of("compare");
  return {
    text: msg().cloudFound.done({ added: ends.filter((p) => !!p.added).length, taken: of("taken"), compare, failed }),
    tone: failed ? (failed === ends.length ? "bad" : "warn") : compare ? "info" : "ok",
  };
}

/** Where a game found here comes from, as a tag: the platform that installed it, else what it runs on. */
function FoundTag({ m }: { m: ImportRequest }) {
  const platforms = usePlatforms();
  const f = m.found;
  const p = f?.platform ? platforms?.find((x) => x.key === f.platform) : undefined;
  const label = p?.name ?? f?.emulator ?? m.game.platform ?? m.game.source.label ?? m.game.source.name ?? null;
  if (!label) return null;
  return (
    <span className="src-tag">
      <PlatformLogo logo={p?.logo ?? f?.logo ?? m.game.source.logo} size={13} />
      {label}
    </span>
  );
}

/** What importing a game does: take the cloud's saves, leave both for its page (progress here too), or leave them to Steam Cloud. */
export const importOutcome = (m: CloudMatch) =>
  m.found.storeAppid != null ? msg().cloudFound.willSteam : m.found.saveFiles > 0 ? msg().cloudFound.willCompare : msg().cloudFound.willTake;

/**
 * The games found here, ticked; 〔导入 N 个〕 (`onImport`) brings them all.
 * Once that began (`running`, the games it took), each row says how far it
 * is. Closing it then leaves them to come in the background.
 */
export function CloudImportDialog({
  matches,
  running,
  onImport,
  onOpen,
  onClose,
}: {
  matches: CloudMatch[];
  running: ImportRequest[] | null;
  onImport: (chosen: CloudMatch[]) => void;
  /** A game's page, to compare its saves. */
  onOpen: (key: string) => void;
  onClose: () => void;
}) {
  const t = useT();
  const c = t.cloudFound;
  const all = useImportRows();
  const [picked, setPicked] = useState<ReadonlySet<string>>(() => new Set(matches.map((m) => m.game.key)));
  const chosen = matches.filter((m) => picked.has(m.game.key));
  const flip = (key: string) =>
    setPicked((p) => {
      const n = new Set(p);
      if (n.has(key)) n.delete(key);
      else n.add(key);
      return n;
    });

  const rows = (running ?? []).flatMap((m) => (all[m.game.key] ? [all[m.game.key]] : []));
  const { done, share } = importShare(rows);
  const ended = !!running && rows.length > 0 && done === rows.length;

  const facts = (m: ImportRequest, outcome?: string) => (
    <>
      <span className="sync-thumb cf-cover">
        <Cover name={m.game.name} cover={m.game.art.cover} />
      </span>
      <span className="cf-text">
        <b title={m.game.name}>{m.game.name}</b>
        <span className="cf-sub">
          <FoundTag m={m} />
          {outcome && <span className="muted small">{outcome}</span>}
        </span>
      </span>
    </>
  );

  return (
    <Modal
      title={running ? (ended ? c.titleDone : c.titleRunning) : c.title}
      onClose={onClose}
      footer={
        running ? (
          <>
            <span className="muted small grow" aria-live="polite">
              {ended ? importSummary(rows).text : c.running(done, rows.length)}
            </span>
            <Button kind={ended ? "primary" : "secondary"} onClick={onClose}>
              {ended ? c.finish : c.inBackground}
            </Button>
          </>
        ) : (
          <>
            <span className="muted small grow">{c.chosen(chosen.length, matches.length)}</span>
            <Button onClick={onClose}>{t.common.cancel}</Button>
            <Button kind="primary" icon="download" disabled={chosen.length === 0} onClick={() => onImport(chosen)}>
              {c.importN(chosen.length)}
            </Button>
          </>
        )
      }
    >
      {running ? <ProgressBar value={share} title={c.running(done, rows.length)} /> : <p className="muted small">{c.intro}</p>}
      <div className="cf-list" role="group" aria-label={c.title}>
        {running
          ? running.map((m) => {
              const row = all[m.game.key];
              return (
                <div key={m.game.key} className={`cf-row static${row && isEnd(row.step) ? " ended" : ""}`}>
                  {facts(m)}
                  {row && <ImportState row={row} onOpen={onOpen} />}
                </div>
              );
            })
          : matches.map((m) => {
              const on = picked.has(m.game.key);
              return (
                <button key={m.game.key} type="button" role="checkbox" aria-checked={on} className={`cf-row${on ? " on" : ""}`} onClick={() => flip(m.game.key)}>
                  <Tick on={on} />
                  {facts(m, importOutcome(m))}
                </button>
              );
            })}
      </div>
    </Modal>
  );
}
