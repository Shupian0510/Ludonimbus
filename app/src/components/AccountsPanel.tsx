// Settings → 账号 (docs/ui-design.md, section 3): the game platforms
// Ludonimbus signs in to for play time and achievements. Xbox signs in with
// a code entered on Microsoft's page (only in a build made with a Microsoft
// app); RetroAchievements takes the user's name and Web API key.
import { useEffect, useState } from "react";
import { api, errorText, inTauri, type XboxDeviceCode, type XboxStatus } from "../api";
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
      <RaAccount />
    </>
  );
}

function XboxAccount() {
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
