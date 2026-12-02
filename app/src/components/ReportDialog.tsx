// One-click report (docs/ui-design.md §4.2): what Ludonimbus knows about a
// problem, as an issue the user reads and edits first. Paths without the
// user's name, no tokens or e-mail addresses (core report::redact). "Send
// to the developer" goes through the relay built into release builds (the
// issue is public, attached saves are not); "Open on GitHub" puts the text
// on the clipboard and opens the issue page.
import { useEffect, useState } from "react";
import { api, errorText, ReportDraft, ReportKind } from "../api";
import { bytes } from "../format";
import { useT } from "../i18n";
import { Button, Modal, Spinner, useUi } from "./ui";

/** What the sidebar's 「反馈」 offers to report, the most asked for first. */
const CHOICES: ReportKind[] = ["missingRule", "misdetected", "saveNotFound", "unconvertible", "feedback"];

/**
 * `choose`: opened from the sidebar's 「反馈」, so the user first picks what
 * it is about (a missing rule, a misdetected game…); the draft follows.
 */
export function ReportDialog({ kind: given, gameKey, note, choose, onClose }: { kind: ReportKind; gameKey?: string; note?: string; choose?: boolean; onClose: () => void }) {
  const t = useT();
  const r = t.report;
  const ui = useUi();
  const [kind, setKind] = useState(given);
  const [draft, setDraft] = useState<ReportDraft | null>(null);
  const [title, setTitle] = useState("");
  /** The user's own words, above what Ludonimbus knows. */
  const [what, setWhat] = useState("");
  const [body, setBody] = useState("");
  const [withSaves, setWithSaves] = useState(false);
  const [busy, setBusy] = useState(false);
  const [sent, setSent] = useState<string | null>(null);

  useEffect(() => {
    api.reportDraft(kind, gameKey ?? null, note ?? null).then(
      (d) => {
        setDraft(d);
        setTitle(d.title);
        setBody(d.body);
      },
      (e) => ui.toast(errorText(e), "bad"),
    );
  }, [kind, gameKey, note]);

  /** The issue's text: the user's words first, then the details. */
  const text = () => (what.trim() ? `${what.trim()}\n\n${body}` : body);

  const send = async () => {
    setBusy(true);
    try {
      setSent(await api.reportSend(kind, title, text(), gameKey ?? null, withSaves));
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };

  const onGitHub = async () => {
    try {
      await navigator.clipboard.writeText(text());
      ui.toast(r.copied);
    } catch {
      /* the page still opens; the user copies the text */
    }
    api.openPath(await api.reportIssuePage(kind, title)).catch(() => undefined);
  };

  const saveSize = draft?.saves.reduce((n, s) => n + s.size, 0) ?? 0;
  return (
    <Modal title={r.title} onClose={onClose} wide busy={busy}>
      {!draft ? (
        <Spinner />
      ) : sent ? (
        <div className="report-sent">
          <p>{r.sent}</p>
          <Button small icon="link" onClick={() => api.openPath(sent).catch(() => undefined)}>
            {r.openIssue}
          </Button>
        </div>
      ) : (
        <div className="report-form form">
          {choose && (
            <div className="report-kinds" role="radiogroup" aria-label={r.kindLabel}>
              {CHOICES.map((k) => (
                <button key={k} type="button" role="radio" aria-checked={k === kind} className={`chip${k === kind ? " on" : ""}`} onClick={() => setKind(k)}>
                  {r.kinds[k]}
                </button>
              ))}
            </div>
          )}
          {choose && <p className="small">{r.kindHints[kind]}</p>}
          <p className="muted small">{r.intro}</p>
          <label>
            <span>{r.titleLabel}</span>
            <input className="input" value={title} maxLength={200} onChange={(e) => setTitle(e.target.value)} />
          </label>
          <label>
            <span>{r.whatLabel}</span>
            <textarea className="input" value={what} rows={3} placeholder={r.whatPlaceholder} autoFocus onChange={(e) => setWhat(e.target.value)} />
          </label>
          <label>
            <span>{r.bodyLabel}</span>
            <textarea className="input mono report-body" value={body} rows={12} onChange={(e) => setBody(e.target.value)} />
          </label>
          {draft.canSend && draft.saves.length > 0 && (
            <label className="report-check">
              <input type="checkbox" checked={withSaves} onChange={(e) => setWithSaves(e.target.checked)} />
              <span className="small">{r.withSaves(draft.saves.length, bytes(saveSize))}</span>
            </label>
          )}
          <div className="row">
            {draft.canSend && (
              <Button kind="primary" icon="upload" onClick={send} disabled={busy || !title.trim()}>
                {busy ? r.sending : r.send}
              </Button>
            )}
            <Button onClick={onGitHub} disabled={busy}>
              {r.github}
            </Button>
          </div>
          <p className="muted small">{draft.canSend ? r.privacy : r.noRelay}</p>
        </div>
      )}
    </Modal>
  );
}
