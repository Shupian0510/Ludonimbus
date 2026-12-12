import { useEffect, useState } from "react";
import { api, errorText, UpdateInfo, UpdateProgress } from "../api";
import { bytes } from "../format";
import { currentLang, useT } from "../i18n";
import { useTauriEvent } from "../useTauriEvent";
import { Button, Modal, ProgressBar, useUi } from "./ui";
import { pluginStep } from "./updates";

/**
 * Release notes hold both halves of the changelog ("### 中文" and
 * "### English"); show the one matching the interface language.
 */
export function localNotes(notes: string): string {
  const zh = notes.indexOf("### 中文");
  const en = notes.indexOf("### English");
  if (zh < 0 || en < 0) return notes;
  const [start, end] = currentLang() === "zh-CN" ? [zh, en > zh ? en : notes.length] : [en, zh > en ? zh : notes.length];
  return notes.slice(start, end).replace(/^### .*\n+/, "").trim();
}

export function UpdateDialog({ info, onClose }: { info: UpdateInfo; onClose: () => void }) {
  const ui = useUi();
  const t = useT();
  const [installing, setInstalling] = useState(false);
  const [progress, setProgress] = useState<UpdateProgress | null>(null);

  useTauriEvent<UpdateProgress>("update-progress", setProgress);

  // Linux: the Decky plugin comes along (updates.ts).
  const [plugin, setPlugin] = useState(false);
  useEffect(() => {
    api.handheldInfo().then(
      (i) => setPlugin(!!pluginStep({ app: info, decky: i.decky })),
      () => undefined,
    );
  }, [info]);

  const install = async () => {
    setInstalling(true);
    try {
      await api.installUpdate();
    } catch (e) {
      ui.toast(errorText(e), "bad");
      setInstalling(false);
    }
  };

  const pct = progress?.total ? Math.min(100, Math.round((progress.downloaded / progress.total) * 100)) : null;

  return (
    <Modal
      title={t.update.title(info.version)}
      onClose={() => !installing && onClose()}
      busy={installing}
      footer={
        info.byHand ? (
          <Button kind="primary" onClick={onClose}>
            {t.handheld.gotIt}
          </Button>
        ) : (
          <>
            <Button kind="ghost" onClick={onClose} disabled={installing}>
              {t.common.later}
            </Button>
            <Button kind="primary" icon="download" onClick={install} disabled={installing}>
              {installing ? t.update.installing : t.update.install}
            </Button>
          </>
        )
      }
    >
      <p className="muted small">{t.update.current(info.current)}</p>
      {info.notes ? <div className="release-notes">{localNotes(info.notes)}</div> : <p className="muted">{t.update.noNotes}</p>}
      {installing && (
        <div className="update-progress">
          <ProgressBar value={pct == null ? null : pct / 100} />
          <span className="muted small">
            {progress
              ? t.update.downloaded(bytes(progress.downloaded), progress.total ? bytes(progress.total) : null)
              : t.update.connecting}
            {pct === 100 ? t.update.installingNow : ""}
          </span>
        </div>
      )}
      {plugin && <p className="muted small">{t.update.plugin}</p>}
      {info.byHand ? <p>{info.byHand}</p> : <p className="muted small">{t.update.note}</p>}
    </Modal>
  );
}
