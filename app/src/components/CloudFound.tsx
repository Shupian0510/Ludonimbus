// The cloud's games that turn out to be installed on this PC (docs/ui-design.md,
// section 3): one line in the library the first time they are seen, and the
// list it opens, where they are ticked and imported together. Each import is
// the grey card's 「导入」 (cloudImport.ts).
import { useState } from "react";
import { addMatch, type CloudMatch, restoreFromCloud } from "../cloudImport";
import { errorText } from "../api";
import { msg, useT } from "../i18n";
import { Cover } from "./Library";
import { PlatformLogo, usePlatforms } from "./Platforms";
import { Button, Hint, Icon, Modal, Tick, useUi } from "./ui";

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

/** Where a game found here comes from, as a tag: the platform that installed it, else what the scan knows of it. */
function FoundTag({ m }: { m: CloudMatch }) {
  const platforms = usePlatforms();
  const p = m.found.platform ? platforms?.find((x) => x.key === m.found.platform) : undefined;
  const label = p?.name ?? m.found.adapterName ?? m.found.emulator ?? null;
  if (!label) return null;
  return (
    <span className="src-tag">
      <PlatformLogo logo={p?.logo} size={13} />
      {label}
    </span>
  );
}

/** What importing a game does: take the cloud's saves, or (progress here too) add it and leave both for its page. */
export const importOutcome = (m: CloudMatch) => (m.found.saveFiles > 0 ? msg().cloudFound.willCompare : msg().cloudFound.willTake);

/** The games found here, ticked; 〔导入 N 个〕 adds each and takes its saves where they can simply be replaced. */
export function CloudImportDialog({ matches, onClose, onDone }: { matches: CloudMatch[]; onClose: () => void; onDone: (keys: string[]) => Promise<void> }) {
  const t = useT();
  const c = t.cloudFound;
  const ui = useUi();
  const [picked, setPicked] = useState<ReadonlySet<string>>(() => new Set(matches.map((m) => m.game.key)));
  const chosen = matches.filter((m) => picked.has(m.game.key));
  const flip = (key: string) =>
    setPicked((p) => {
      const n = new Set(p);
      if (n.has(key)) n.delete(key);
      else n.add(key);
      return n;
    });

  const run = async () => {
    const keys: string[] = [];
    let taken = 0;
    const failed: string[] = [];
    for (const m of chosen) {
      try {
        const r = await restoreFromCloud(m.game, () => addMatch(m.game, m.found));
        keys.push(r.key);
        if (r.restored) taken++;
      } catch (e) {
        failed.push(`${m.game.name}：${errorText(e)}`);
      }
    }
    if (failed.length) ui.toast(failed.join("\n"), "bad");
    if (keys.length) ui.toast(msg().cloudFound.done(keys.length, taken), taken < keys.length ? "info" : "ok");
    await onDone(keys);
  };

  return (
    <Modal
      title={c.title}
      onClose={onClose}
      footer={
        <>
          <span className="muted small grow">{c.chosen(chosen.length, matches.length)}</span>
          <Button onClick={onClose}>{t.common.cancel}</Button>
          <Button kind="primary" icon="download" disabled={chosen.length === 0} onClick={run} busyText={t.hub.activity.restoring}>
            {c.importN(chosen.length)}
          </Button>
        </>
      }
    >
      <p className="muted small">{c.intro}</p>
      <div className="cf-list" role="group" aria-label={c.title}>
        {matches.map((m) => {
          const on = picked.has(m.game.key);
          return (
            <button key={m.game.key} type="button" role="checkbox" aria-checked={on} className={`cf-row${on ? " on" : ""}`} onClick={() => flip(m.game.key)}>
              <Tick on={on} />
              <span className="sync-thumb cf-cover">
                <Cover name={m.game.name} cover={m.game.art.cover} />
              </span>
              <span className="cf-text">
                <b title={m.game.name}>{m.game.name}</b>
                <span className="cf-sub">
                  <FoundTag m={m} />
                  <span className="muted small">{importOutcome(m)}</span>
                </span>
              </span>
            </button>
          );
        })}
      </div>
    </Modal>
  );
}
