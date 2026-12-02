import { useEffect, useRef, useState } from "react";
import { api, ArtChoice, ArtGame, ArtKind, errorText, GameView, SgdbGame, SgdbImage, SteamArtOutcome, SteamArtState } from "../api";
import { msg, useT } from "../i18n";
import { useTauriEvent } from "../useTauriEvent";
import { DeviceChip, When } from "./kit";
import { Badge, Button, Hint, Icon, Spinner, Toggle, useUi } from "./ui";

const KINDS: ArtKind[] = ["cover", "wide", "hero", "logo", "icon"];

/**
 * SteamGridDB's answers while the app runs: the drawer opened again, a tab
 * switched back, shows them at once instead of asking again.
 */
const searched = new Map<string, SgdbGame[]>();
const imagesOf = new Map<string, SgdbImage[]>();

/** How Steam took an image the app put into it in the background (`art-steam`, library.rs `to_steam_later`). */
interface ArtSteamEvent {
  key: string;
  kind: ArtKind;
  outcome?: SteamArtOutcome;
  error?: string;
}

/** Enter the SteamGridDB API key (shown when none is saved). */
export function SgdbKeyForm({ keyPage, onSaved }: { keyPage: string; onSaved: () => void }) {
  const ui = useUi();
  const t = useT();
  const [key, setKey] = useState("");
  const save = async () => {
    try {
      await api.sgdbSetKey(key);
      ui.toast(msg().art.keySaved);
      onSaved();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  return (
    <div className="sgdb-key">
      <p className="muted small">
        {t.art.keyBefore}{" "}
        <button className="link small" onClick={() => api.openPath(keyPage)}>
          {t.art.keyLink}
        </button>{" "}
        {t.art.keyAfter}
      </p>
      <div className="row">
        <input className="input mono" type="password" value={key} onChange={(e) => setKey(e.target.value)} placeholder="SteamGridDB API Key" autoComplete="off" />
        <Button kind="primary" onClick={save} disabled={!key.trim()}>
          {t.common.save}
        </Button>
      </div>
    </div>
  );
}

/** Where an image came from, as a short name (`null`: nothing worth saying). */
function sourceName(source: string | null | undefined): string | null {
  const a = msg().art;
  if (!source || source === "cloud") return null;
  if (source === "steam") return "Steam";
  if (source === "file") return a.fromFile;
  return "SteamGridDB";
}

/**
 * Who chose the image in use: picked automatically (Steam's own image, or
 * SteamGridDB's most popular) or the user's choice, with where and when.
 */
function ChoiceFacts({ choice, deviceName }: { choice: ArtChoice; deviceName: string }) {
  const t = useT();
  const user = choice.by === "user";
  const from = sourceName(choice.source);
  return (
    <span className="art-facts">
      <Badge tone={user ? "info" : "muted"}>{user ? t.art.mine : t.art.auto}</Badge>
      {user && choice.device && <DeviceChip name={choice.device} here={choice.device === deviceName} />}
      {user && choice.at && <When at={choice.at} />}
      {from && <span className="muted small">{from}</span>}
      <Hint text={user ? t.art.mineHint : t.art.autoHint} />
    </span>
  );
}

/**
 * Pick artwork for a game: SteamGridDB images, most popular first (applied
 * on click), or local files. The image in use leads, marked as picked
 * automatically or as the user's choice; a choice goes to the user's other
 * devices and can go back to automatic. For a game in Steam the image goes
 * into Steam too (a switch turns that off), and Steam's own image can be put
 * back.
 */
export function ArtPicker({
  gameKey,
  name,
  current,
  deviceName,
  sgdb,
  onApplied,
}: {
  gameKey: string;
  name: string;
  current: GameView["art"] | null;
  /** This device's name, to tell a choice made here from one made elsewhere. */
  deviceName?: string;
  /**
   * The game on SteamGridDB images were taken from before (`GameView.artGame`):
   * searched for instead of `name`, which may be in a language SteamGridDB
   * doesn't know.
   */
  sgdb?: ArtGame | null;
  onApplied: () => void;
}) {
  const ui = useUi();
  const t = useT();
  const [status, setStatus] = useState<{ hasKey: boolean; keyPage: string } | null>(null);
  // Remembered once an image of it is used (here, or before).
  const [known, setKnown] = useState<ArtGame | null>(sgdb ?? null);
  const [query, setQuery] = useState(sgdb?.name ?? name);
  const [games, setGames] = useState<SgdbGame[] | null>(null);
  const [game, setGame] = useState<SgdbGame | null>(null);
  const [kind, setKind] = useState<ArtKind>("cover");
  const [images, setImages] = useState<SgdbImage[] | null>(null);
  const [applied, setApplied] = useState<Partial<Record<ArtKind, number | "local">>>({});
  const [busy, setBusy] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [steam, setSteam] = useState<SteamArtState | null>(null);
  const [toSteam, setToSteam] = useState(true);
  const [choices, setChoices] = useState<Partial<Record<string, ArtChoice>>>({});
  /** How Steam took the last change, when it needs saying. */
  const [took, setTook] = useState<SteamArtOutcome | null>(null);
  /** Kinds whose new image is still going into Steam (in the background). */
  const [toSteamNow, setToSteamNow] = useState<Set<ArtKind>>(new Set());

  const loadStatus = () => api.sgdbStatus().then(setStatus, (e) => setError(errorText(e)));
  const loadSteam = () => api.artSteamState(gameKey).then(setSteam, () => setSteam(null));
  const loadChoices = () => api.artChoices(gameKey).then((list) => setChoices(Object.fromEntries(list.map((c) => [c.kind, c]))), () => {});
  useEffect(() => {
    loadStatus();
    loadSteam();
    loadChoices();
  }, []);
  useEffect(() => setTook(null), [kind]);

  const inSteam = !!steam?.kinds.includes(kind);
  const choice = choices[kind];
  const isMine = choice?.by === "user";
  const changed = (outcome: SteamArtOutcome) => {
    setTook(outcome.restart || outcome.iconWaits ? outcome : null);
    loadSteam();
    loadChoices();
    onApplied();
  };
  // The image went into Steam in the background: how Steam took it.
  const sent = (k: ArtKind) => setToSteamNow((s) => new Set([...s].filter((x) => x !== k)));
  useTauriEvent<ArtSteamEvent>("art-steam", (e) => {
    if (e.key !== gameKey) return;
    sent(e.kind);
    if (e.error) ui.toast(msg().art.steamFailed(e.error), "warn");
    if (e.outcome && e.kind === kind) setTook(e.outcome.restart || e.outcome.iconWaits ? e.outcome : null);
    loadSteam();
  });
  /** The image chosen goes into Steam too (in the background, see `art-steam`). */
  const sending = (k: ArtKind) => {
    setToSteamNow((s) => new Set(s).add(k));
    // Never left spinning: Steam answers within seconds (a plugin gets 8 s at most).
    window.setTimeout(() => sent(k), 45000);
  };

  // Only the latest search shows (the automatic one and a typed one can overlap).
  const searchSeq = useRef(0);
  const search = async (term: string) => {
    const seq = ++searchSeq.current;
    setError(null);
    const kept = searched.get(term.trim().toLowerCase());
    setGames(kept ?? null);
    if (kept) return setGame(kept.find((g) => g.id === known?.id) ?? kept[0] ?? null);
    try {
      const list = await api.sgdbSearch(term);
      if (list.length > 0) searched.set(term.trim().toLowerCase(), list);
      if (seq !== searchSeq.current) return;
      setGames(list);
      setGame(list.find((g) => g.id === known?.id) ?? list[0] ?? null);
    } catch (e) {
      if (seq !== searchSeq.current) return;
      setError(errorText(e));
      setGames([]);
    }
  };

  useEffect(() => {
    if (status?.hasKey) search(sgdb?.name ?? name);
  }, [status?.hasKey, name, sgdb?.name]);

  useEffect(() => {
    if (!game) return setImages([]);
    // Switching tabs quickly: a slower answer for the previous kind must not
    // fill this one (a click would then set, say, a cover as the logo).
    let live = true;
    const at = `${game.id}:${kind}`;
    const kept = imagesOf.get(at);
    if (kept) {
      setImages(kept);
      return;
    }
    setImages(null);
    api.sgdbImages(game.id, kind).then(
      (list) => {
        const sorted = [...list].sort((a, b) => b.score - a.score);
        imagesOf.set(at, sorted);
        if (live) setImages(sorted);
      },
      (e) => {
        if (!live) return;
        setError(errorText(e));
        setImages([]);
      },
    );
    return () => void (live = false);
  }, [game, kind]);

  const apply = async (img: SgdbImage) => {
    setBusy(img.id);
    try {
      // The game it is of is remembered: searched for next time, and automatic artwork comes from it.
      const of = game ? { id: game.id, name: game.name } : null;
      const outcome = await api.artSetUrl(gameKey, kind, img.url, inSteam && toSteam, of);
      if (inSteam && toSteam) sending(kind);
      if (of) setKnown(of);
      setApplied({ ...applied, [kind]: img.id });
      changed(outcome);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setBusy(null);
    }
  };

  const local = async () => {
    const file = await api.pickImage();
    if (!file) return;
    try {
      const outcome = await api.artSetFile(gameKey, kind, file, inSteam && toSteam);
      if (inSteam && toSteam) sending(kind);
      setApplied({ ...applied, [kind]: "local" });
      changed(outcome);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const restore = async () => {
    try {
      const outcome = await api.artSteamRestore(gameKey, kind);
      ui.toast(msg().art.restored(msg().art.kinds[kind].label));
      changed(outcome);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const backToAuto = async () => {
    try {
      const outcome = await api.artAuto(gameKey, kind);
      ui.toast(msg().art.backToAutoDone(msg().art.kinds[kind].label));
      const rest = { ...applied };
      delete rest[kind];
      setApplied(rest);
      changed(outcome);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const currentUrl = current?.[kind] ?? null;
  /** The kind shows an image: picked automatically, chosen here or before (the tab's tick). */
  const hasImage = (k: ArtKind) => applied[k] !== undefined || !!current?.[k] || choices[k]?.by === "user";
  /** The SteamGridDB image in use, when it is one of these. */
  const inUse = (img: SgdbImage) => (choice?.source ? choice.source === img.url : applied[kind] === img.id);

  return (
    <div className="art-picker">
      <div className="tabs tabs-tight">
        {KINDS.map((k) => (
          <button key={k} className={kind === k ? "on" : ""} onClick={() => setKind(k)}>
            {t.art.kinds[k].label}
            {hasImage(k) && <Icon name="check" size={12} />}
          </button>
        ))}
      </div>

      <div className="art-now" key={kind}>
        <div className={`art-now-image art-${kind}${currentUrl ? "" : " empty"}`}>
          {currentUrl ? <img src={currentUrl} alt="" /> : <Icon name="image" size={22} />}
        </div>
        <div className="art-now-side">
          <span className="muted small">{t.art.kinds[kind].hint}</span>
          {choice?.by ? <ChoiceFacts choice={choice} deviceName={deviceName ?? ""} /> : <span className="muted small">{t.art.currentNone}</span>}
          <div className="row">
            <Button small icon="folder" onClick={local}>
              {t.art.local}
            </Button>
            {isMine && (
              <Button small kind="ghost" icon="restore" onClick={backToAuto} title={t.art.backToAutoHint}>
                {t.art.backToAuto}
              </Button>
            )}
            {!isMine && steam?.restorable.includes(kind) && (
              <Button small kind="ghost" icon="restore" onClick={restore}>
                {t.art.restore}
              </Button>
            )}
          </div>
        </div>
      </div>

      {inSteam && (
        <div className="row art-steam">
          <Toggle checked={toSteam} onChange={setToSteam} />
          <span className="small">{t.art.inSteam}</span>
          <Hint text={t.art.inSteamHint} />
        </div>
      )}
      {toSteamNow.has(kind) && (
        <div className="row muted small">
          <span className="spinner" />
          {t.art.toSteamNow}
        </div>
      )}
      {took && !toSteamNow.has(kind) && (
        <div className="row muted small">
          <Icon name={took.iconWaits ? "warn" : "steam"} size={14} />
          {took.iconWaits ? t.art.iconWaits : t.art.restart}
          <Hint text={took.iconWaits ? t.art.iconWaitsHint : t.art.restartHint} />
        </div>
      )}

      {!status ? (
        <Spinner />
      ) : !status.hasKey ? (
        <SgdbKeyForm keyPage={status.keyPage} onSaved={loadStatus} />
      ) : (
        <>
          <div className="row">
            <input className="input" value={query} onChange={(e) => setQuery(e.target.value)} onKeyDown={(e) => e.key === "Enter" && search(query)} placeholder={t.art.searchPlaceholder} />
            <Button small icon="search" onClick={() => search(query)}>
              {t.art.search}
            </Button>
            <Hint text={t.art.searchHint} />
          </div>
          {known && known.name !== name && (
            <div className="row muted small art-known">
              <Icon name="bookmark" size={13} />
              {t.art.remembered(known.name)}
            </div>
          )}
          {games && games.length > 1 && (
            <div className="chips">
              {games.slice(0, 8).map((g) => (
                <button key={g.id} className={`chip${game?.id === g.id ? " on" : ""}`} onClick={() => setGame(g)}>
                  {g.name}
                  {g.year ? t.art.year(g.year) : ""}
                </button>
              ))}
            </div>
          )}
          {error && <div className="health health-warn small">{error}</div>}
          {games && games.length === 0 && !error && <p className="muted small">{t.art.notFound}</p>}
          {!images ? (
            <Spinner />
          ) : images.length === 0 ? (
            game && <p className="muted small">{t.art.noImages}</p>
          ) : (
            <div className={`art-grid art-grid-${kind}`}>
              {images.slice(0, 24).map((img) => (
                <button
                  key={img.id}
                  className={`art-thumb${inUse(img) ? " on" : ""}`}
                  onClick={() => apply(img)}
                  disabled={busy !== null}
                  title={`${img.width}×${img.height} · ${t.art.score(img.score)}${img.author ? ` · ${img.author}` : ""}`}
                >
                  <img src={img.thumb} alt="" loading="lazy" />
                  {busy === img.id && <span className="spinner" />}
                  {inUse(img) && (
                    <span className="art-tick">
                      <Icon name="check" size={14} />
                    </span>
                  )}
                </button>
              ))}
            </div>
          )}
        </>
      )}
    </div>
  );
}
