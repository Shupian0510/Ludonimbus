// Big screen: a one-press report (the desktop's ReportDialog): what
// Ludonimbus knows, a line in the user's own words typed with the big
// screen's keyboard, and "send to the developer" through the relay built into
// release builds. Without the relay it says to use the desktop view, where the
// text goes to GitHub.
import { useEffect, useRef, useState } from "react";
import { api, errorText, type ReportDraft, type ReportKind } from "../api";
import { Spinner, useUi } from "../components/ui";
import { msg, useT } from "../i18n";
import { Dialog } from "./Dialog";
import { Keyboard } from "./Keyboard";

export function ReportBig({ kind, gameKey, onClose }: { kind: ReportKind; gameKey: string | null; onClose: () => void }) {
  const t = useT();
  const r = t.report;
  const h = t.handheld;
  const ui = useUi();
  const [draft, setDraft] = useState<ReportDraft | null>(null);
  const [what, setWhat] = useState("");
  const [typing, setTyping] = useState(false);
  const [busy, setBusy] = useState(false);
  // Drafted once for this game (onClose changes with every render of the page under it).
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    api.reportDraft(kind, gameKey, null).then(setDraft, (e) => {
      ui.toast(errorText(e), "bad");
      close.current();
    });
  }, [kind, gameKey, ui]);

  const send = async () => {
    if (!draft) return;
    setBusy(true);
    try {
      await api.reportSend(kind, draft.title, what.trim() ? `${what.trim()}\n\n${draft.body}` : draft.body, gameKey, false);
      ui.toast(msg().report.sent, "ok");
      onClose();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };

  if (typing) return <Keyboard title={r.whatLabel} value={what} placeholder={r.whatPlaceholder} onChange={() => undefined} onDone={(v) => (setWhat(v), setTyping(false))} onCancel={() => setTyping(false)} />;
  return (
    <Dialog
      title={r.title}
      onClose={onClose}
      buttons={[
        ...(draft?.canSend ? [{ b: "a" as const, label: busy ? r.sending : r.send, onPress: () => void send(), disabled: busy }] : []),
        { b: "x", label: what ? h.reportEdit : h.reportSay, onPress: () => setTyping(true), disabled: !draft },
        { b: "b", label: h.cancel, onPress: onClose },
      ]}
    >
      {!draft ? (
        <Spinner />
      ) : (
        <>
          <p>
            <b>{draft.title}</b>
          </p>
          {what && <p>{what}</p>}
          <pre className="hh-report-body" data-scroll>{draft.body}</pre>
          <p className="muted">{draft.canSend ? r.privacy : h.reportDesktop}</p>
        </>
      )}
    </Dialog>
  );
}
