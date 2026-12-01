// Big screen: the game platforms' accounts (the first-run guide's accounts
// step and Settings), for play time and achievements. Xbox shows its sign-in
// code on screen with a QR code of Microsoft's page for the phone; Epic signs
// in on its own page in a window (touch screen, or the phone).
import { useEffect, useState } from "react";
import { api, errorText, type EpicStatus, type XboxDeviceCode, type XboxStatus } from "../api";
import { Badge, Icon, Spinner, useUi } from "../components/ui";
import { msg, useT } from "../i18n";

/** A QR code made by the app (an SVG), as an image. */
const svgUrl = (svg: string) => `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;

export function Accounts({ onChanged }: { onChanged?: () => void }) {
  return (
    <div className="hh-setup">
      <Xbox onChanged={onChanged} />
      <Epic onChanged={onChanged} />
    </div>
  );
}

function Xbox({ onChanged }: { onChanged?: () => void }) {
  const t = useT();
  const x = t.accounts;
  const ui = useUi();
  const [s, setS] = useState<XboxStatus | null>(null);
  const [code, setCode] = useState<XboxDeviceCode | null>(null);
  const [qr, setQr] = useState<string | null>(null);
  useEffect(() => {
    api.xboxStatus().then(setS, () => setS(null));
  }, []);
  // A build without a Microsoft app has no Xbox account.
  if (!s?.available) return null;

  const signIn = async () => {
    try {
      const c = await api.xboxSignInStart();
      setCode(c);
      api.qrSvg(c.verificationUri).then(setQr, () => setQr(null));
      const next = await api.xboxSignInWait();
      setS(next);
      ui.toast(msg().accounts.xboxSignedIn(next.account?.gamertag ?? ""), "ok");
      onChanged?.();
    } catch (e) {
      const text = errorText(e);
      if (!text.includes("已取消") && !/cancel/i.test(text)) ui.toast(text, "bad");
    } finally {
      setCode(null);
      setQr(null);
    }
  };

  return (
    <div className="hh-setup-row hh-account">
      <span>
        <b>Xbox</b>
        <span className="muted">{s.account ? x.xboxGames(s.titles, s.inLibrary) : x.xboxWhat}</span>
        {code && (
          <span className="hh-account-code">
            <span>{t.handheld.accounts.phone(code.verificationUri.replace(/^https?:\/\/(www\.)?/, ""))}</span>
            <span className="hh-code mono">{code.userCode}</span>
            <span className="muted">
              <Spinner /> {x.waiting}
            </span>
          </span>
        )}
      </span>
      {code ? (
        <span className="hh-row tight">
          {qr && <img className="hh-qr small" src={svgUrl(qr)} alt={t.handheld.cloudSetup.qrAlt} />}
          <button data-nav onClick={() => void api.xboxSignInCancel()}>
            {t.handheld.cancel}
          </button>
        </span>
      ) : s.account ? (
        <Badge tone="ok">{s.account.gamertag}</Badge>
      ) : (
        <button data-nav onClick={() => void signIn()}>
          <Icon name="gamepad" size={20} /> {x.signIn}
        </button>
      )}
    </div>
  );
}

function Epic({ onChanged }: { onChanged?: () => void }) {
  const t = useT();
  const x = t.accounts;
  const ui = useUi();
  const [s, setS] = useState<EpicStatus | null>(null);
  const [signing, setSigning] = useState(false);
  useEffect(() => {
    api.epicStatus().then(setS, () => setS(null));
  }, []);
  if (!s) return null;

  const signIn = async () => {
    setSigning(true);
    try {
      const next = await api.epicSignIn();
      setS(next);
      ui.toast(msg().accounts.epicSignedIn(next.account?.displayName ?? ""), "ok");
      onChanged?.();
    } catch (e) {
      const text = errorText(e);
      if (!text.includes("已取消") && !/cancel/i.test(text)) ui.toast(text, "bad");
    } finally {
      setSigning(false);
    }
  };

  return (
    <div className="hh-setup-row hh-account">
      <span>
        <b>Epic Games</b>
        <span className="muted">{s.account ? x.epicGames(s.games, s.inLibrary) : x.epicWhat}</span>
        {signing && (
          <span className="muted">
            <Spinner /> {x.epicWaiting}
          </span>
        )}
      </span>
      {signing ? (
        <button data-nav onClick={() => void api.epicSignInCancel()}>
          {t.handheld.cancel}
        </button>
      ) : s.account ? (
        <Badge tone="ok">{s.account.displayName || s.account.accountId}</Badge>
      ) : (
        <button data-nav onClick={() => void signIn()}>
          <Icon name="gamepad" size={20} /> {x.epicSignIn}
        </button>
      )}
    </div>
  );
}
