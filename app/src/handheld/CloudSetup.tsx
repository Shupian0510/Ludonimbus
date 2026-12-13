// Big screen: connecting a cloud with the controller (the first-run guide's
// cloud step, Settings → Cloud), every cloud the desktop offers:
// - Nutstore, WebDAV and S3 are typed on the big screen's keyboard; a QR code
//   opens Nutstore's app-password page on a phone;
// - Google Drive signs in with a code entered on a phone where this build has
//   the TV client (settings.googleTv), else in the browser;
// - Quark and Baidu Netdisk sign in in a window (scan with the phone app),
//   once OpenList is downloaded;
// - a local folder is one a cloud app keeps in sync, or any folder (an SD
//   card) picked with the big screen's file browser.
// Changing from a connected cloud is asked first; the old cloud keeps its saves.
import { useEffect, useState } from "react";
import { type AccountInfo, api, errorText, type GoogleDeviceCode, type OpenListInfo, type S3Config, type Settings, type SyncFolder, type WebDavConfig } from "../api";
import { isNutstore, NUTSTORE_DAV, NUTSTORE_SECURITY, type Preset, s3Presets, webdavPresets } from "../components/CloudForms";
import { Badge, Icon, ProgressBar, Spinner } from "../components/ui";
import { bytes } from "../format";
import { msg, useI18n, useT } from "../i18n";
import { useTauriEvent } from "../useTauriEvent";
import { Browse } from "./Browse";
import { Dialog } from "./Dialog";
import { Keyboard } from "./Keyboard";
import { focusFirst, Hints, useButtons } from "./nav";

export type CloudOption = "nutstore" | "webdav" | "s3" | "google" | "quark" | "baiduOpenList" | "folder";

/** The options in the order that suits the language, as the desktop guide has them. */
function optionsFor(lang: string): CloudOption[] {
  return lang === "zh-CN" ? ["baiduOpenList", "quark", "nutstore", "google", "webdav", "s3", "folder"] : ["google", "webdav", "folder", "s3", "nutstore", "quark", "baiduOpenList"];
}

/** Which option the connected cloud is. */
function currentOf(s: Settings): CloudOption | null {
  const c = s.cloud;
  switch (c.kind) {
    case "webDav":
      return isNutstore(c.url) ? "nutstore" : "webdav";
    case "s3":
      return "s3";
    case "googleDrive":
      return "google";
    case "quark":
      return "quark";
    case "baiduOpenList":
      return "baiduOpenList";
    case "localFolder":
      return "folder";
    default:
      return null;
  }
}

/** A QR code made by the app (an SVG), as an image. */
const svgUrl = (svg: string) => `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;

/** Text that means the user cancelled (nothing to show). */
const cancelled = (text: string) => text.includes("已取消") || /cancel/i.test(text);

interface FormProps {
  settings: Settings;
  onBack: () => void;
  onDone: (text: string) => Promise<void>;
  /** Run `go` once the user agrees to change clouds (right away when nothing else is connected, or it is this one). */
  confirmSwitch: (name: string, option: CloudOption, go: () => void) => void;
}

export function CloudSetup({
  settings,
  onDone,
  onBack,
  onSkip,
  note,
}: {
  settings: Settings;
  /** Connected: the text to show. */
  onDone: (text: string) => Promise<void>;
  onBack: () => void;
  /** The guide: on without a cloud for now (Y, and a row under the list). */
  onSkip?: () => void;
  /** A line over the list (the guide's, about folders and several devices). */
  note?: string;
}) {
  const { t, lang } = useI18n();
  const c = t.handheld.cloudSetup;
  const [open, setOpen] = useState<CloudOption | null>(null);
  // Back from an option, the highlight is on it again.
  const [last, setLast] = useState<CloudOption | null>(null);
  const current = currentOf(settings);
  const [asking, setAsking] = useState<{ name: string; go: () => void } | null>(null);
  const confirmSwitch = (name: string, option: CloudOption, go: () => void) => {
    if (settings.cloud.kind === "none" || option === current) return go();
    setAsking({ name, go });
  };
  useEffect(() => {
    if (open) return;
    const id = requestAnimationFrame(focusFirst);
    return () => cancelAnimationFrame(id);
  }, [open]);
  useButtons({ b: onBack, y: onSkip });

  const nameOf =(o: CloudOption) => (o === "nutstore" ? t.cloud.nutstore.title : o === "webdav" ? "WebDAV" : o === "google" ? "Google Drive" : o === "folder" ? t.cloudNames.localFolder : t.cloudNames[o]);
  const props: FormProps = { settings, onBack: () => setOpen(null), onDone, confirmSwitch };
  const form =
    open === "nutstore" ? (
      <Nutstore {...props} />
    ) : open === "webdav" ? (
      <WebDav {...props} />
    ) : open === "s3" ? (
      <S3 {...props} />
    ) : open === "google" ? (
      <Google {...props} />
    ) : open === "quark" || open === "baiduOpenList" ? (
      <OpenList drive={open} {...props} />
    ) : open === "folder" ? (
      <Folder {...props} note={note} />
    ) : null;

  return (
    <>
      {form ?? (
        <>
          <main className="hh-main">
            <p className="muted hh-intro">{t.onboarding.cloud.lead}</p>
            <div className="hh-list">
              {optionsFor(lang).map((o, i) => (
                <button
                  key={o}
                  data-nav
                  data-autofocus={(last ? o === last : current ? o === current : i === 0) || undefined}
                  className={`hh-list-row hh-cloud-row${o === current ? " on" : ""}`}
                  onClick={() => {
                    setLast(o);
                    setOpen(o);
                  }}
                >
                  <Icon name={o === "folder" ? "folder" : "cloud"} size={22} />
                  <span className="hh-cloud-name">
                    <b>{nameOf(o)}</b>
                    <span className="muted">{c.lines[o]}</span>
                  </span>
                  {o === current && <Badge tone="ok">{c.current}</Badge>}
                </button>
              ))}
              {onSkip && (
                <button data-nav className="hh-list-row muted" onClick={onSkip}>
                  {c.later}
                </button>
              )}
            </div>
          </main>
          <Hints
            items={[
              ["a", c.choose],
              ...(onSkip ? ([["y", c.later]] as Array<["y", string]>) : []),
              ["b", t.handheld.back],
            ]}
          />
        </>
      )}
      {asking && (
        <Dialog
          title={t.cloud.switchTitle(asking.name)}
          onClose={() => setAsking(null)}
          buttons={[
            {
              b: "a",
              label: t.cloud.switch,
              onPress: () => {
                const go = asking.go;
                setAsking(null);
                go();
              },
            },
            { b: "b", label: t.handheld.cancel, onPress: () => setAsking(null) },
          ]}
        >
          <p>{t.cloud.switchText}</p>
        </Dialog>
      )}
    </>
  );
}

// ------------------------------------------------------------------ fields

type Field = { key: string; label: string; value: string; secret?: boolean; placeholder?: string; mono?: boolean };

/** Rows of a form: A opens the keyboard for one. */
function Fields({ fields, onEdit }: { fields: Field[]; onEdit: (f: Field) => void }) {
  const t = useT();
  return (
    <div className="hh-list hh-fields">
      {fields.map((f) => (
        <button key={f.key} data-nav className="hh-list-row hh-field" onClick={() => onEdit(f)}>
          <span className="hh-field-label">{f.label}</span>
          <span className={`hh-field-value${f.value ? "" : " muted"}${f.mono && f.value ? " mono" : ""}`}>
            {f.value ? (f.secret ? "•".repeat(Math.min(f.value.length, 16)) : f.value) : (f.placeholder ?? t.handheld.cloudSetup.empty)}
          </span>
        </button>
      ))}
    </div>
  );
}

/** A field being typed: the keyboard over the form. */
function useEditing(set: (key: string, v: string) => void) {
  const [editing, setEditing] = useState<Field | null>(null);
  const keyboard = editing && (
    <Keyboard
      title={editing.label}
      value={editing.value}
      secret={editing.secret}
      placeholder={editing.placeholder}
      onChange={() => undefined}
      onDone={(v) => {
        set(editing.key, editing.secret ? v : v.trim());
        setEditing(null);
      }}
      onCancel={() => setEditing(null)}
    />
  );
  return { edit: setEditing, keyboard };
}

function Result({ result }: { result: { ok: boolean; text: string } | null }) {
  if (!result) return null;
  return <p className={result.ok ? "hh-ok" : "hh-warn"}>{result.text}</p>;
}

function Presets<T>({ presets, onPick }: { presets: Preset<T>[]; onPick: (p: Preset<T>) => void }) {
  const t = useT();
  return (
    <div className="hh-row hh-presets">
      <span className="muted">{t.cloud.common}</span>
      {presets.map((p) => (
        <button key={p.label} data-nav className="hh-chip" onClick={() => onPick(p)}>
          {p.label}
        </button>
      ))}
    </div>
  );
}

/** Testing and connecting a WebDAV or S3 cloud. */
function useStore({ onDone, confirmSwitch }: FormProps) {
  const [busy, setBusy] = useState<"test" | "connect" | null>(null);
  const [result, setResult] = useState<{ ok: boolean; text: string } | null>(null);
  const describe = (a: AccountInfo) => {
    const m = msg();
    return m.cloud.testOk(a.label) + (a.used != null && a.total != null ? ` · ${m.settings.used(bytes(a.used), bytes(a.total))}` : "");
  };
  const test = async (cloud: WebDavConfig | S3Config, secret: string) => {
    setBusy("test");
    setResult(null);
    try {
      setResult({ ok: true, text: describe(await api.cloudTest(cloud, secret)) });
    } catch (e) {
      setResult({ ok: false, text: errorText(e) });
    } finally {
      setBusy(null);
    }
  };
  const connect = (cloud: WebDavConfig | S3Config, secret: string, name: string, option: CloudOption) =>
    confirmSwitch(name, option, async () => {
      setBusy("connect");
      setResult(null);
      try {
        const label = await api.cloudConnect(cloud, secret);
        await onDone(msg().cloud.connected(name, label));
      } catch (e) {
        setResult({ ok: false, text: errorText(e) });
      } finally {
        setBusy(null);
      }
    });
  return { busy, result, test, connect };
}

function StoreButtons({ ready, busy, onConnect, onTest }: { ready: boolean; busy: "test" | "connect" | null; onConnect: () => void; onTest: () => void }) {
  const t = useT();
  return (
    <div className="hh-row">
      <button data-nav className="primary" disabled={!ready || busy !== null} onClick={onConnect}>
        <Icon name="cloud" size={20} /> {busy === "connect" ? t.cloud.connecting : t.cloud.connect}
      </button>
      <button data-nav disabled={!ready || busy !== null} onClick={onTest}>
        {busy === "test" ? t.cloud.testing : t.cloud.test}
      </button>
    </div>
  );
}

function useFormFocus() {
  useEffect(() => {
    const id = requestAnimationFrame(focusFirst);
    return () => cancelAnimationFrame(id);
  }, []);
}

// ------------------------------------------------------------------ the clouds

function Nutstore(props: FormProps) {
  const { settings, onBack } = props;
  const t = useT();
  const n = t.cloud.nutstore;
  const c = t.handheld.cloudSetup;
  const cur = settings.cloud.kind === "webDav" && isNutstore(settings.cloud.url) ? settings.cloud : null;
  const [user, setUser] = useState(cur?.username ?? "");
  const [password, setPassword] = useState("");
  const [qr, setQr] = useState<string | null>(null);
  useEffect(() => {
    api.qrSvg(NUTSTORE_SECURITY).then(setQr, () => setQr(null));
  }, []);
  const store = useStore(props);
  const { edit, keyboard } = useEditing((k, v) => (k === "user" ? setUser(v) : setPassword(v)));
  const cfg: WebDavConfig = { kind: "webDav", url: cur?.url ?? NUTSTORE_DAV, username: user.trim(), folder: cur?.folder ?? "Ludonimbus" };
  const saved = cur != null && cur.username === cfg.username;
  const ready = cfg.username !== "" && (password !== "" || saved);
  useFormFocus();
  useButtons({ b: onBack });
  return (
    <>
      <main className="hh-main hh-form">
        <h2>{n.title}</h2>
        <div className="hh-form-cols">
          <ol className="hh-steps">
            <li>{c.nutstoreScan}</li>
            <li>{n.step2}</li>
            <li>{n.step3}</li>
          </ol>
          {qr && <img className="hh-qr" src={svgUrl(qr)} alt={c.qrAlt} />}
        </div>
        <Fields
          fields={[
            { key: "user", label: n.account, value: user, placeholder: n.accountPlaceholder },
            { key: "password", label: n.appPassword, value: password, secret: true, placeholder: saved ? t.cloud.savedKeep : undefined },
          ]}
          onEdit={edit}
        />
        <p className="muted small">{n.appPasswordHint}</p>
        <Result result={store.result} />
        <StoreButtons ready={ready} busy={store.busy} onConnect={() => store.connect(cfg, password, n.title, "nutstore")} onTest={() => store.test(cfg, password)} />
      </main>
      <Hints
        items={[
          ["a", c.edit],
          ["b", t.handheld.back],
        ]}
      />
      {keyboard}
    </>
  );
}

function WebDav(props: FormProps) {
  const { settings, onBack } = props;
  const t = useT();
  const c = t.cloud;
  const h = t.handheld.cloudSetup;
  const cur = settings.cloud.kind === "webDav" && !isNutstore(settings.cloud.url) ? settings.cloud : null;
  const [cfg, setCfg] = useState<WebDavConfig>(cur ?? { kind: "webDav", url: "", username: "", folder: "Ludonimbus" });
  const [password, setPassword] = useState("");
  const [hint, setHint] = useState<string | null>(null);
  const store = useStore(props);
  const { edit, keyboard } = useEditing((k, v) => (k === "password" ? setPassword(v) : setCfg((x) => ({ ...x, [k]: v }))));
  const saved = cur != null && cur.url === cfg.url && cur.username === cfg.username;
  const ready = cfg.url.trim() !== "" && !cfg.url.includes("<") && !cfg.folder.includes("<") && (password !== "" || saved);
  useFormFocus();
  useButtons({ b: onBack });
  return (
    <>
      <main className="hh-main hh-form">
        <h2>WebDAV</h2>
        <p className="muted">{c.webdavIntro}</p>
        <Presets
          presets={webdavPresets(t)}
          onPick={(p) => {
            setCfg(p.apply(cfg));
            setHint(p.hint);
          }}
        />
        {hint && <p className="muted small">{hint}</p>}
        <Fields
          fields={[
            { key: "url", label: c.url, value: cfg.url, placeholder: "https://example.com/dav/", mono: true },
            { key: "username", label: c.username, value: cfg.username },
            { key: "password", label: c.password, value: password, secret: true, placeholder: saved ? c.savedKeep : undefined },
            { key: "folder", label: c.folder, value: cfg.folder, placeholder: "Ludonimbus", mono: true },
          ]}
          onEdit={edit}
        />
        <Result result={store.result} />
        <StoreButtons ready={ready} busy={store.busy} onConnect={() => store.connect(cfg, password, "WebDAV", "webdav")} onTest={() => store.test(cfg, password)} />
      </main>
      <Hints
        items={[
          ["a", h.edit],
          ["b", t.handheld.back],
        ]}
      />
      {keyboard}
    </>
  );
}

function S3(props: FormProps) {
  const { settings, onBack } = props;
  const t = useT();
  const c = t.cloud;
  const h = t.handheld.cloudSetup;
  const cur = settings.cloud.kind === "s3" ? settings.cloud : null;
  const [cfg, setCfg] = useState<S3Config>(cur ?? { kind: "s3", endpoint: "", region: "", bucket: "", prefix: "Ludonimbus", accessKeyId: "", pathStyle: false });
  const [secret, setSecret] = useState("");
  const [hint, setHint] = useState<string | null>(null);
  const store = useStore(props);
  const { edit, keyboard } = useEditing((k, v) => (k === "secret" ? setSecret(v) : setCfg((x) => ({ ...x, [k]: v }))));
  const saved = cur != null && cur.endpoint === cfg.endpoint && cur.accessKeyId === cfg.accessKeyId;
  const ready = cfg.endpoint.trim() !== "" && !cfg.endpoint.includes("<") && cfg.bucket.trim() !== "" && cfg.accessKeyId.trim() !== "" && (secret !== "" || saved);
  useFormFocus();
  useButtons({ b: onBack });
  return (
    <>
      <main className="hh-main hh-form">
        <h2>{t.cloudNames.s3}</h2>
        <p className="muted">{c.s3Intro}</p>
        <Presets
          presets={s3Presets(t)}
          onPick={(p) => {
            setCfg(p.apply(cfg));
            setHint(p.hint);
          }}
        />
        {hint && <p className="muted small">{hint}</p>}
        <Fields
          fields={[
            { key: "endpoint", label: "Endpoint", value: cfg.endpoint, placeholder: "https://s3.example.com", mono: true },
            { key: "region", label: c.region, value: cfg.region, placeholder: c.regionPlaceholder, mono: true },
            { key: "bucket", label: "Bucket", value: cfg.bucket, mono: true },
            { key: "prefix", label: c.prefix, value: cfg.prefix, placeholder: "Ludonimbus", mono: true },
            { key: "accessKeyId", label: "Access Key", value: cfg.accessKeyId, mono: true },
            { key: "secret", label: "Secret Key", value: secret, secret: true, placeholder: saved ? c.savedKeep : undefined },
          ]}
          onEdit={edit}
        />
        <button data-nav className={`hh-list-row${cfg.pathStyle ? " on" : ""}`} onClick={() => setCfg({ ...cfg, pathStyle: !cfg.pathStyle })}>
          {cfg.pathStyle ? "● " : "○ "}
          {c.pathStyle} <span className="muted">· {c.pathStyleHint}</span>
        </button>
        <Result result={store.result} />
        <StoreButtons ready={ready} busy={store.busy} onConnect={() => store.connect(cfg, secret, t.app.cloud.s3, "s3")} onTest={() => store.test(cfg, secret)} />
      </main>
      <Hints
        items={[
          ["a", h.edit],
          ["b", t.handheld.back],
        ]}
      />
      {keyboard}
    </>
  );
}

function Google({ settings, onBack, onDone, confirmSwitch }: FormProps) {
  const t = useT();
  const c = t.handheld.cloudSetup;
  const st = t.settings;
  const phone = settings.googleTv;
  const can = phone || settings.googleBuiltin;
  const [stage, setStage] = useState<"idle" | "code" | "browser">("idle");
  const [code, setCode] = useState<GoogleDeviceCode | null>(null);
  const [qr, setQr] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  useTauriEvent<GoogleDeviceCode>("google-device-code", (g) => {
    setCode(g);
    api.qrSvg(g.verificationUrl).then(setQr, () => setQr(null));
  });
  const start = () =>
    confirmSwitch("Google Drive", "google", async () => {
      setError(null);
      setCode(null);
      setQr(null);
      setStage(phone ? "code" : "browser");
      try {
        const label = phone ? await api.cloudConnectGoogleDevice() : await api.cloudConnectGoogle("", "");
        await onDone(msg().settings.connectedGoogle(label));
      } catch (e) {
        const text = errorText(e);
        if (!cancelled(text)) setError(text);
      } finally {
        setStage("idle");
      }
    });
  const cancel = () => void api.cloudCancelLogin();
  useEffect(() => {
    const id = requestAnimationFrame(focusFirst);
    return () => cancelAnimationFrame(id);
  }, [stage, code]);
  useButtons({ b: stage === "idle" ? onBack : cancel });
  return (
    <>
      <main className="hh-main hh-form">
        <h2>Google Drive</h2>
        {stage === "idle" && (
          <>
            <p className="muted">{st.googleIntro}</p>
            <p>{!can ? c.googleNone : phone ? c.googlePhone : c.googleBrowser}</p>
            {error && <p className="hh-warn">{error}</p>}
            <div className="hh-row">
              <button data-nav className="primary" disabled={!can} onClick={start}>
                <Icon name="cloud" size={20} /> {settings.cloud.kind === "googleDrive" ? t.cloud.reconnect : t.cloud.connect}
              </button>
            </div>
          </>
        )}
        {stage === "code" && (
          <div className="hh-form-cols">
            <div>
              {code ? (
                <>
                  <p>{c.googleSteps(code.verificationUrl.replace(/^https?:\/\/(www\.)?/, ""))}</p>
                  <p className="hh-code mono">{code.userCode}</p>
                  <p className="muted">{c.googleWaiting}</p>
                </>
              ) : (
                <p className="muted">
                  <Spinner /> {c.googleRequesting}
                </p>
              )}
              <div className="hh-row">
                <button data-nav onClick={cancel}>
                  {t.handheld.cancel}
                </button>
              </div>
            </div>
            {qr && <img className="hh-qr" src={svgUrl(qr)} alt={c.qrAlt} />}
          </div>
        )}
        {stage === "browser" && (
          <>
            <p>
              <Spinner /> {st.googleWaiting}
            </p>
            <p className="muted">{c.googleBrowserHint}</p>
            <div className="hh-row">
              <button data-nav onClick={cancel}>
                {t.handheld.cancel}
              </button>
            </div>
          </>
        )}
      </main>
      <Hints items={[["a", t.handheld.select], ["b", stage === "idle" ? t.handheld.back : t.handheld.cancel]]} />
    </>
  );
}

function OpenList({ drive, settings, onBack, onDone, confirmSwitch }: FormProps & { drive: "quark" | "baiduOpenList" }) {
  const t = useT();
  const q = t.cloud.quark;
  const c = t.handheld.cloudSetup;
  const name = t.cloudNames[drive];
  const [info, setInfo] = useState<OpenListInfo | null>(null);
  const [stage, setStage] = useState<"idle" | "download" | "login">("idle");
  const [progress, setProgress] = useState<{ done: number; total: number } | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api.openlistStatus().then(setInfo, () => setInfo(null));
  }, []);
  useTauriEvent<{ done: number; total: number }>("openlist-progress", setProgress);
  const connect = () =>
    confirmSwitch(name, drive, async () => {
      setError(null);
      try {
        if (!info?.installed) {
          setStage("download");
          setProgress(null);
          await api.openlistInstall(null);
          setInfo(await api.openlistStatus());
        }
        setStage("login");
        const label = drive === "quark" ? await api.cloudConnectQuark() : await api.cloudConnectBaiduOpenList();
        await onDone(msg().cloud.connected(name, label));
      } catch (e) {
        const text = errorText(e);
        if (!cancelled(text)) setError(text);
      } finally {
        setStage("idle");
      }
    });
  // Again once the button can be pressed, which waits for `info`.
  const ready = info !== null;
  useEffect(() => {
    const id = requestAnimationFrame(focusFirst);
    return () => cancelAnimationFrame(id);
  }, [stage, ready]);
  useButtons({ b: stage === "login" ? () => void api.cloudCancelLogin() : stage === "download" ? () => undefined : onBack });
  const pct = progress && progress.total > 0 ? Math.round((progress.done / progress.total) * 100) : 0;
  return (
    <>
      <main className="hh-main hh-form">
        <h2>
          {name} <Badge tone="warn">{q.experimental}</Badge>
        </h2>
        <p className="muted">{drive === "quark" ? q.intro : t.cloud.baiduOpenList.intro}</p>
        {info && !info.installed && stage === "idle" && <p className="muted small">{q.needComponent(bytes(info.size), info.license)}</p>}
        {stage === "download" && (
          <div className="hh-files-job">
            <span>{progress ? q.downloading(pct, bytes(progress.done), bytes(progress.total)) : q.preparing}</span>
            <ProgressBar value={progress && progress.total > 0 ? progress.done / progress.total : null} />
          </div>
        )}
        {stage === "login" && (
          <>
            <p>
              <Spinner /> {drive === "quark" ? q.waiting : t.cloud.baiduOpenList.waiting}
            </p>
            <p className="muted">{c.loginWindow}</p>
          </>
        )}
        {error && <p className="hh-warn">{error}</p>}
        <div className="hh-row">
          {stage === "idle" && (
            <button data-nav className="primary" onClick={connect} disabled={!info}>
              <Icon name="cloud" size={20} /> {info && !info.installed ? q.downloadConnect : settings.cloud.kind === drive ? t.cloud.reconnect : t.cloud.connect}
            </button>
          )}
          {stage === "login" && (
            <button data-nav onClick={() => void api.cloudCancelLogin()}>
              {t.handheld.cancel}
            </button>
          )}
        </div>
      </main>
      <Hints items={[["a", t.handheld.select], ["b", stage === "login" ? t.handheld.cancel : t.handheld.back]]} />
    </>
  );
}

function Folder({ settings, onBack, onDone, confirmSwitch, note }: FormProps & { note?: string }) {
  const t = useT();
  const st = t.settings;
  const c = t.handheld.cloudSetup;
  const cur = settings.cloud.kind === "localFolder" ? settings.cloud.path : null;
  const [list, setList] = useState<SyncFolder[] | null>(null);
  const [browsing, setBrowsing] = useState(false);
  const [asking, setAsking] = useState<{ path: string; existing: boolean } | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api.cloudFolderSuggestions().then(setList, () => setList([]));
  }, []);
  useEffect(() => {
    const id = requestAnimationFrame(focusFirst);
    return () => cancelAnimationFrame(id);
  }, [list]);
  const use = (path: string) =>
    confirmSwitch(t.cloudNames.localFolder, "folder", async () => {
      setError(null);
      try {
        await api.cloudUseFolder(path);
        await onDone(msg().settings.folderSet);
      } catch (e) {
        setError(errorText(e));
      }
    });
  useButtons({ b: onBack });
  return (
    <>
      <main className="hh-main hh-form">
        <h2>{t.cloudNames.localFolder}</h2>
        <p className="muted">{st.folderIntro}</p>
        {note && <p className="hh-warn">{note}</p>}
        {cur && <p className="hh-path mono">{cur}</p>}
        {list === null ? (
          <Spinner />
        ) : (
          list.length > 0 && (
            <>
              <h3>{st.folderFound}</h3>
              <div className="hh-list">
                {list.map((f) => (
                  <button key={f.path} data-nav className={`hh-list-row${f.path === cur ? " on" : ""}`} onClick={() => setAsking({ path: f.path, existing: f.existing })}>
                    <Icon name="folder" size={20} />
                    <span className="hh-cloud-name">
                      <b>{f.label}</b>
                      <span className="muted mono">{f.path}</span>
                    </span>
                    {f.existing && <Badge tone="info">{st.folderHasData}</Badge>}
                  </button>
                ))}
              </div>
            </>
          )
        )}
        {error && <p className="hh-warn">{error}</p>}
        <div className="hh-row">
          <button data-nav className={list && list.length > 0 ? "" : "primary"} onClick={() => setBrowsing(true)}>
            <Icon name="folder" size={20} /> {c.pickFolder}
          </button>
        </div>
      </main>
      <Hints
        items={[
          ["a", t.handheld.select],
          ["b", t.handheld.back],
        ]}
      />
      {browsing && (
        <Browse
          title={st.pickCloudFolder}
          mode="folder"
          start={cur}
          onCancel={() => setBrowsing(false)}
          onPick={(p) => {
            // A folder that is there already, as the desktop's folder picker uses it: no question.
            setBrowsing(false);
            use(p);
          }}
        />
      )}
      {asking && (
        <Dialog
          title={st.folderUseTitle}
          onClose={() => setAsking(null)}
          buttons={[
            {
              b: "a",
              label: st.folderUse,
              onPress: () => {
                const p = asking.path;
                setAsking(null);
                use(p);
              },
            },
            { b: "b", label: t.handheld.cancel, onPress: () => setAsking(null) },
          ]}
        >
          <p className="hh-path mono">{asking.path}</p>
          <p className="muted">{st.folderUseText(asking.existing)}</p>
        </Dialog>
      )}
    </>
  );
}
