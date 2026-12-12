// Big screen: a newer Ludonimbus, or a newer Decky plugin in it, asked in the
// middle of the screen: what there is, what is new, and one press. It comes by
// itself a moment after opening, once per version, when nothing else is going
// on (`useUpdateOffer`); its row in the settings opens the same.
import { useEffect, useRef, useState } from "react";
import { api, errorText, type UpdateProgress } from "../api";
import { deckyPutIn } from "../components/decky";
import { ProgressBar, useUi } from "../components/ui";
import { localNotes } from "../components/Update";
import { type Newer, pluginStep } from "../components/updates";
import { bytes } from "../format";
import { useT } from "../i18n";
import { useTauriEvent } from "../useTauriEvent";
import { Dialog } from "./Dialog";
import { quietFor, useButtonsFirst } from "./nav";

const LATER_KEY = "ludonimbus.hh.later";

/** Nothing was pressed for this long: it doesn't come up under a thumb. */
const QUIET_MS = 1_500;
/** A press this soon after it came was meant for the page. */
const TOO_SOON_MS = 350;

/** What an offer is about, to know it again: "" for nothing to offer. */
function offerOf(n: Newer): string {
  if (n.app) return `app ${n.app.version}`;
  const plugin = pluginStep(n);
  return plugin ? `decky ${plugin.to}` : "";
}

function later(offer?: string): string | null {
  try {
    if (offer) localStorage.setItem(LATER_KEY, offer);
    return localStorage.getItem(LATER_KEY);
  } catch {
    return offer ?? null;
  }
}

/**
 * Whether to ask now: by itself when what is newer wasn't put off yet, as
 * soon as `free` (a section shows) and nothing is open or pressed; or
 * because `open` was called.
 */
export function useUpdateOffer(newer: Newer, free: boolean) {
  const [asking, setAsking] = useState<null | "itself" | "asked">(null);
  const offer = offerOf(newer);
  const due = !!offer && free && !asking && later() !== offer;
  useEffect(() => {
    if (!due) return;
    const id = setInterval(() => quietFor(QUIET_MS) && setAsking("itself"), 300);
    return () => clearInterval(id);
  }, [due]);
  return {
    /** Something is newer (the dot at Settings). */
    news: !!offer,
    asking,
    open: () => setAsking("asked"),
    close: () => {
      if (offer) later(offer);
      setAsking(null);
    },
  };
}

export function Updates({ newer, itself, onClose }: { newer: Newer; itself: boolean; onClose: () => void }) {
  const t = useT();
  const h = t.handheld;
  const ui = useUi();
  // What it was about when it came: a look in between doesn't change it.
  const [{ app, decky, plugin }] = useState(() => ({ ...newer, plugin: pluginStep(newer) }));
  const [busy, setBusy] = useState(false);
  const [progress, setProgress] = useState<UpdateProgress | null>(null);
  useTauriEvent<UpdateProgress>("update-progress", setProgress);

  const came = useRef(performance.now());
  useButtonsFirst(() => itself && performance.now() - came.current < TOO_SOON_MS);

  const update = async () => {
    setBusy(true);
    try {
      if (app) {
        // The app starts again by itself, and the plugin follows (components/updates.ts).
        await api.installUpdate();
        return;
      }
      if (decky) await deckyPutIn(decky, ui);
      onClose();
    } catch (e) {
      ui.toast(errorText(e), "bad");
      setBusy(false);
      setProgress(null);
    }
  };

  const part = progress?.total ? Math.min(1, progress.downloaded / progress.total) : null;
  return (
    <Dialog
      title={h.newer}
      onClose={busy ? () => undefined : onClose}
      buttons={
        busy
          ? []
          : app?.byHand
            ? [{ b: "a", label: h.gotIt, onPress: onClose }]
            : [
                { b: "a", label: app ? t.update.install : h.deckyUpdate, onPress: () => void update() },
                { b: "b", label: t.common.later, onPress: onClose },
              ]
      }
    >
      <dl className="hh-newer">
        {app && <Step name="Ludonimbus" from={app.current} to={app.version ?? ""} />}
        {plugin && <Step name={h.deckyTitle} from={plugin.from} to={plugin.to} />}
      </dl>
      {app?.byHand && <p>{app.byHand}</p>}
      {app?.notes && <Notes text={localNotes(app.notes)} />}
      {busy && (
        // In the place of the buttons.
        <div className="hh-newer-going" role="status">
          <ProgressBar value={app ? part : null} />
          <p>
            {!app ? t.update.installing : progress ? t.update.downloaded(bytes(progress.downloaded), progress.total ? bytes(progress.total) : null) : t.update.connecting}
            {app && part === 1 && t.update.installingNow}
          </p>
        </div>
      )}
    </Dialog>
  );
}

/** What is new: the changelog's list. The directions and the right stick scroll it (nav.tsx). */
function Notes({ text }: { text: string }) {
  const lines = text.split("\n").filter((x) => x.trim());
  return (
    <ul className="hh-newer-notes" data-scroll>
      {lines.map((x, i) => (
        <li key={i} className={/^\s*[-*] /.test(x) ? undefined : "plain"}>
          {x.replace(/^\s*(?:[-*]|#+) /, "")}
        </li>
      ))}
    </ul>
  );
}

function Step({ name, from, to }: { name: string; from: string; to: string }) {
  return (
    <div>
      <dt>{name}</dt>
      <dd>
        {from && <span>{from}</span>}
        {from && <i aria-hidden>→</i>}
        <b>{to}</b>
      </dd>
    </div>
  );
}
