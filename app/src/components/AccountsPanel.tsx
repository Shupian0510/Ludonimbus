// Settings → 账号 (docs/ui-design.md, section 3): the game platforms
// Ludonimbus signs in to for play time and achievements. Xbox signs in with
// a code entered on Microsoft's page (only in a build made with a Microsoft
// app); Epic signs in on its own login page in a private window (play time
// only: Epic has no public API for a player's achievements); RetroAchievements
// takes the user's name and Web API key.
import { useEffect, useState } from "react";
import { api, errorText, inTauri, type EpicStatus, type XboxDeviceCode, type XboxStatus } from "../api";
import { msg, useT } from "../i18n";
import { RaAccount } from "./Achievements";
import { When } from "./kit";
import { Badge, Button, Hint, Icon, Popconfirm, Spinner, useUi } from "./ui";

function open(url: string) {
  if (inTauri) api.openPath(url).catch(() => {});
  else window.open(url, "_blank");
}

export function AccountsPanel() {
  return (
    <>
      <XboxAccount />
      <EpicAccount />
      <RaAccount />
    </>
  );
}

/** Also the first-run guide's accounts step (Onboarding.tsx). */
export function XboxAccount() {
  const t = useT();
  const x = t.accounts;
  const ui = useUi();
  const [s, setS] = useState<XboxStatus | null>(null);
  const [code, setCode] = useState<XboxDeviceCode | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    api.xboxStatus().then(setS, () => setS(null));
  }, []);
  // A build without a Microsoft app has no Xbox account.
  if (!s?.available) return null;

  const signIn = async () => {
    try {
      const c = await api.xboxSignInStart();
      setCode(c);
      open(c.verificationUri);
      const next = await api.xboxSignInWait();
      setS(next);
      ui.toast(msg().accounts.xboxSignedIn(next.account?.gamertag ?? ""), "ok");
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setCode(null);
    }
  };
  const copy = () => {
    if (code) navigator.clipboard?.writeText(code.userCode).then(() => ui.toast(msg().accounts.copied, "ok"), () => undefined);
  };
  const refresh = async () => {
    setBusy(true);
    try {
      setS(await api.xboxRefresh());
      ui.toast(msg().accounts.refreshed, "ok");
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };
  const signOut = async () => {
    try {
      setS(await api.xboxSignOut());
      ui.toast(msg().accounts.xboxSignedOut, "ok");
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  return (
    <section className="panel form" id="settings-xbox">
      <div className="panel-head">
        <Icon name="gamepad" />
        <h3>Xbox</h3>
        <Hint text={x.xboxHint} />
      </div>
      {code ? (
        // Waiting for the code on Microsoft's page.
        <div className="account-code">
          <p className="muted small">{x.enterCode}</p>
          <div className="row">
            <code className="account-code-value">{code.userCode}</code>
            <Button small kind="ghost" icon="copy" onClick={copy}>
              {x.copy}
            </Button>
            <Button small kind="ghost" icon="locate" onClick={() => open(code.verificationUri)}>
              {x.openPage}
            </Button>
          </div>
          <div className="row">
            <Spinner /> <span className="muted small">{x.waiting}</span>
            <Button small kind="ghost" onClick={() => void api.xboxSignInCancel()}>
              {t.common.cancel}
            </Button>
          </div>
        </div>
      ) : s.account ? (
        <>
          <div className="row">
            <Badge tone="ok">{s.account.gamertag}</Badge>
            <span className="muted small">
              {x.xboxGames(s.titles, s.inLibrary)}
              {s.fetchedAt && (
                <>
                  {" · "}
                  <When at={s.fetchedAt} />
                </>
              )}
            </span>
          </div>
          <div className="row">
            <Button small icon="sync" disabled={busy} onClick={refresh}>
              {x.refresh}
            </Button>
            <Popconfirm title={x.signOutConfirm} confirm={x.signOut} onConfirm={signOut}>
              <Button small kind="ghost" icon="x">
                {x.signOut}
              </Button>
            </Popconfirm>
          </div>
        </>
      ) : (
        <>
          <p className="muted small">{x.xboxWhat}</p>
          <div className="row">
            <Button small kind="primary" icon="gamepad" onClick={signIn}>
              {x.signIn}
            </Button>
          </div>
        </>
      )}
    </section>
  );
}

/** Also the first-run guide's accounts step (Onboarding.tsx). */
export function EpicAccount() {
  const t = useT();
  const x = t.accounts;
  const ui = useUi();
  const [s, setS] = useState<EpicStatus | null>(null);
  const [signing, setSigning] = useState(false);
  const [busy, setBusy] = useState(false);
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
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setSigning(false);
    }
  };
  const refresh = async () => {
    setBusy(true);
    try {
      setS(await api.epicRefresh());
      ui.toast(msg().accounts.refreshed, "ok");
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };
  const signOut = async () => {
    try {
      setS(await api.epicSignOut());
      ui.toast(msg().accounts.epicSignedOut, "ok");
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  return (
    <section className="panel form" id="settings-epic">
      <div className="panel-head">
        <Icon name="gamepad" />
        <h3>Epic Games</h3>
        <Hint text={x.epicHint} />
      </div>
      {signing ? (
        <div className="row">
          <Spinner /> <span className="muted small">{x.epicWaiting}</span>
          <Button small kind="ghost" onClick={() => void api.epicSignInCancel()}>
            {t.common.cancel}
          </Button>
        </div>
      ) : s.account ? (
        <>
          <div className="row">
            <Badge tone="ok">{s.account.displayName || s.account.accountId}</Badge>
            <span className="muted small">
              {x.epicGames(s.games, s.inLibrary)}
              {s.fetchedAt && (
                <>
                  {" · "}
                  <When at={s.fetchedAt} />
                </>
              )}
            </span>
          </div>
          <div className="row">
            <Button small icon="sync" disabled={busy} onClick={refresh}>
              {x.refresh}
            </Button>
            <Popconfirm title={x.epicSignOutConfirm} confirm={x.signOut} onConfirm={signOut}>
              <Button small kind="ghost" icon="x">
                {x.signOut}
              </Button>
            </Popconfirm>
          </div>
        </>
      ) : (
        <>
          <p className="muted small">{x.epicWhat}</p>
          <div className="row">
            <Button small kind="primary" icon="gamepad" onClick={signIn}>
              {x.epicSignIn}
            </Button>
          </div>
        </>
      )}
    </section>
  );
}
