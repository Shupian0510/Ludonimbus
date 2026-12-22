// Saves the cloud has and this PC doesn't (a grey card in the game library;
// docs/archive/plan-phase5.md §5, V2). The page opens on 「从云端恢复」: which
// platform's saves, into which game on this PC, one button. A game that was
// just installed and never started is found too, and so is the version Steam
// installed here: it joins the library as Steam's own game, backed up or
// synced as the user picks (its saves stay the ones here). A version already in
// the library that keeps the very same files (a Switch game's recompilation)
// gets them by syncing with these. Below it: the
// game's versions and playtime from the cloud, installing the game itself
// from a backup, and the saves themselves.
import { Fragment, useEffect, useMemo, useState } from "react";
import { api, CloudGameInfo, CloudOnlyView, errorText, type Found, type OtherInstall, Overview, ShortcutView, type SteamCloudApp } from "../api";
import { forgetScan, quickScan } from "../cloudImport";
import { joinVersion } from "../cloudJoin";
import { keepsAlike, matchCloud, steamGame } from "../cloudMatch";
import { bytes, duration, playtimeSources, playtimeTip } from "../format";
import { startImport, useImportRows } from "../importRun";
import { msg, useT } from "../i18n";
import { steamChosen, steamPlan } from "../steamCloudBack";
import { AccountPicker, useAccounts } from "./AddGame";
import { importText } from "./CloudFound";
import { CloudDevices, familyOf, type Member, variantLabel, VersionSwitch } from "./SaveLibrary";
import { Saves } from "./Saves";
import { TakeOverDialog } from "./SteamCloud";
import { Bars, DeviceChip, Stat, When } from "./kit";
import { Button, Hint, Icon, Modal, Spinner, useUi } from "./ui";

/** Where the saves go on this PC: the game found here, the version Steam installed here, another version in the library (`version:<key>`), a program the user picks, or nowhere yet. */
type Target = "found" | "steam" | "picked" | "none" | `version:${string}`;

export function CloudGameDetail({
  game,
  overview,
  onBack,
  onOpen,
  onChanged,
  onAdded,
}: {
  game: CloudOnlyView;
  overview: Overview;
  onBack: () => void;
  onOpen: (key: string) => void;
  onChanged: () => Promise<void>;
  /** Restored to this PC: show its game page. */
  onAdded: (key: string) => Promise<void>;
}) {
  const t = useT();
  const s = t.savelib;
  const ui = useUi();
  const [info, setInfo] = useState<CloudGameInfo | null>(null);
  const [shortcuts, setShortcuts] = useState(false);
  const [heroFailed, setHeroFailed] = useState(false);
  const hero = !heroFailed ? game.art.hero : null;

  useEffect(() => {
    api.cloudGameInfo(game.key).then(setInfo, () => setInfo({ playtime: game.playtime, gameBackup: null }));
  }, [game.key, game.playtime]);

  // The games on this PC, as the quick scan finds them (stores, Steam
  // shortcuts, emulators): one that was installed and never started counts.
  const [found, setFound] = useState<Found[] | null>(null);
  useEffect(() => {
    let live = true;
    quickScan().then(
      (f) => live && setFound(f),
      () => live && setFound([]),
    );
    return () => void (live = false);
  }, []);
  // Matched over all of the cloud's games: one found here stands for one of them.
  const match = useMemo(() => (found ? matchCloud(overview.cloudOnly, found.filter((f) => !f.notInstalled)).get(game.key) : undefined), [found, game.key, overview.cloudOnly]);
  const row = useImportRows()[game.key];
  // The version Steam installed here (Steam's games aren't the quick scan's):
  // an install outside the library that is this game, and how Steam Cloud
  // stands with it.
  const [steamInstall, setSteamInstall] = useState<OtherInstall | null>(null);
  const [steamApp, setSteamApp] = useState<SteamCloudApp | null>(null);
  useEffect(() => {
    let live = true;
    api.otherInstalls(game.key).then(
      (l) => {
        const i = l.find((x) => x.same && x.store === "steam") ?? null;
        if (!live) return;
        setSteamInstall(i);
        const appid = i ? Number(i.id.slice("steam:".length)) : NaN;
        if (Number.isInteger(appid)) api.steamCloudApps().then((apps) => live && setSteamApp(apps.find((a) => a.appid === appid) ?? null), () => undefined);
      },
      () => undefined,
    );
    return () => void (live = false);
  }, [game.key]);
  // Steam Cloud keeps it (backing up is a choice), unless the backend says it doesn't: Ludonimbus syncs it then.
  const cloudChoices = steamApp?.shown.cloudChoices ?? true;
  const [steamMode, setSteamMode] = useState<"backup" | "sync" | null>(null);
  const mode = steamMode ?? (cloudChoices ? "backup" : "sync");
  const [taking, setTaking] = useState<{ key: string; name: string } | null>(null);
  const [picked, setPicked] = useState<string | null>(null);
  const [target, setTarget] = useState<Target | null>(null);
  // The platforms the cloud has saves of, and the versions already on this PC:
  // those that keep the very same files can take these, the others need a
  // conversion (through their page).
  const family = useMemo(() => familyOf(overview, game.key), [overview, game.key]);
  const inCloud = family.filter((m) => !!m.cloud);
  const onThisPc = family.filter((m) => !!m.game);
  const alike = onThisPc.filter((m) => keepsAlike(game, m.game?.format.scope));
  // A console's own saves are no game here without a program that plays them.
  const needsProgram = game.source.kind === "console";
  // Until the user chooses: the version on the platform the saves were made
  // on (Steam's), the game found here, a version in the library with the same
  // files, else the saves alone.
  const chosen: Target | null =
    target ??
    (steamInstall && game.installedBy === "steam" ? "steam" : match ? "found" : alike.length > 0 ? `version:${alike[0].key}` : steamInstall ? "steam" : needsProgram ? null : "none");
  const version = alike.find((m) => chosen === `version:${m.key}`);

  /**
   * 「恢复」: the game joins this PC, as the one found here or with the
   * program picked, then the cloud's saves are written where it keeps them.
   * Only saves that can simply be replaced (none here, or an older version):
   * a game that already has other progress here opens on its page with both
   * sides instead, nothing written.
   */
  const restore = async (as: { found?: Found; exe?: string }) => {
    const [end] = await startImport([{ game, ...as }]);
    forgetScan();
    const s = end.step;
    if (s.kind === "failed") ui.toast(s.message, "bad");
    else ui.toast(s.kind === "taken" || s.kind === "same" ? msg().savelib.added(game.name) : msg().savelib.addedOnly(game.name), s.kind === "compare" ? "info" : "ok");
    if (end.added) await onAdded(end.added);
  };

  const restoreChosen = () => (version ? restoreVersion(version) : restore({ found: chosen === "found" ? match : undefined, exe: chosen === "picked" && picked ? picked : undefined }));

  /** Into a version of the library that keeps the very same files: the two sync from now on. */
  const restoreVersion = async (m: Member) => {
    const end = await joinVersion(game, m);
    ui.toast(end.text, end.tone);
    if (!end.done) return;
    await onChanged();
    onOpen(m.key);
  };

  /** Into a shortcut the scan didn't match by itself: it keeps its place in Steam. */
  const restoreShortcut = (sc: ShortcutView) =>
    restore({
      found: {
        ...steamGame(0, sc.suggestedName),
        id: `steam:${sc.account}:${sc.appid}`,
        platform: undefined,
        storeGame: false,
        storeAppid: null,
        installStore: null,
        exe: sc.wrappedKey ? null : sc.exe,
        args: sc.wrappedKey ? "" : sc.launchOptions,
        install: sc.startDir || null,
        steamAccount: sc.account,
        steamAppid: sc.appid,
        adapter: sc.adapter,
        saves: sc.saves,
        wrappedKey: sc.wrappedKey ?? undefined,
      },
    });

  /**
   * Into the version Steam installed: it joins the library as Steam's own
   * game, and its saves stay the ones here. 备份: Steam Cloud keeps syncing,
   * Ludonimbus keeps versions; 同步: Ludonimbus syncs instead of Steam Cloud
   * (the take-over dialog turns the game's Steam Cloud off).
   */
  const restoreSteam = async () => {
    const appid = steamInstall ? Number(steamInstall.id.slice("steam:".length)) : NaN;
    if (!Number.isInteger(appid)) return;
    try {
      const [d] = await api.steamCloudAdd([appid]);
      if (!d?.key || d.error) throw new Error(d?.error ?? "");
      forgetScan();
      // Added backed up, or synced when Steam Cloud doesn't keep it.
      const s = await api.steamCloudStatus(d.key);
      if (mode === "sync" && steamPlan(s, "sync").first === "takeOver") return setTaking({ key: d.key, name: game.name });
      const said = steamChosen(s.shown.now === "sync" ? "sync" : "backup", s.shown, game.name, false);
      if (said.tone === "warn") ui.note(said.text, said.tone);
      else ui.toast(said.text, said.tone);
      await onAdded(d.key);
    } catch (e) {
      ui.toast(errorText(e).replace(/^[A-Z_]+:\s*/, ""), "bad");
    }
  };

  const pickExe = async () => {
    try {
      const exe = await api.pickExe();
      if (!exe) return;
      setPicked(exe);
      setTarget("picked");
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const install = async () => {
    try {
      // Added without a program; its page opens the restore dialog.
      const key = await api.addFromCloud(game.key, null, null, null);
      await api.requestInstall(key);
      await onAdded(key);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const playtime = info?.playtime ?? game.playtime;
  const played = playtime.devices.filter((d) => d.secs > 0);
  const sources = playtimeSources(playtime);
  const option = (id: Target, title: string, detail: string | null, tag?: string, mark?: { logo: string | null; label: string }) => (
    <button type="button" role="radio" aria-checked={chosen === id} className={`restore-option${chosen === id ? " on" : ""}`} onClick={() => setTarget(id)}>
      <span className="restore-radio" aria-hidden />
      <span className="restore-option-text">
        <b>{title}</b>
        {detail && <code className="path small">{detail}</code>}
        {mark && (
          <span className="restore-mark">
            {mark.logo && <img className="src-logo" src={mark.logo} alt="" width={14} height={14} />}
            {mark.label}
          </span>
        )}
      </span>
      {tag && <span className="restore-tag">{tag}</span>}
    </button>
  );
  const u = t.steamUse;
  return (
    <div className="detail">
      <div className={`hero${hero ? "" : game.art.cover ? " hero-plain" : " hero-none"}`} style={!hero && game.art.cover ? { backgroundImage: `url(${game.art.cover})` } : undefined}>
        {hero && <img className="hero-img missing-art" src={hero} alt="" onError={() => setHeroFailed(true)} />}
        <div className="hero-shade" />
        <button className="back" onClick={onBack}>
          <Icon name="back" /> {t.library.title}
        </button>
        <div className="hero-title">
          <h1>{game.name}</h1>
        </div>
      </div>

      {/* The game's versions, as on the page of a version that is here. */}
      <VersionSwitch overview={overview} current={game.key} onOpen={onOpen} />

      <div className="detail-body">
        <section className="restore-panel">
          <div className="restore-head">
            <Icon name="cloud" />
            <h3>{s.addTitle}</h3>
            <Hint text={s.cloudBannerText} />
            {playtime.totalSecs > 0 && (
              <Stat icon="clock" title={playtimeTip(playtime)}>
                {duration(playtime.totalSecs)}
              </Stat>
            )}
          </div>

          <div className="restore-step">
            <span className="restore-n">1</span>
            <div className="restore-body">
              <span className="restore-label">{s.restoreFrom}</span>
              <div className="chips">
                {inCloud.map((m) => (
                  <button key={m.key} type="button" className={`chip${m.key === game.key ? " on" : ""}`} aria-pressed={m.key === game.key} onClick={() => m.key !== game.key && onOpen(m.key)}>
                    {m.source.logo && <img className="src-logo" src={m.source.logo} alt="" width={15} height={15} />}
                    {variantLabel(m)}
                  </button>
                ))}
              </div>
            </div>
          </div>

          <div className="restore-step">
            <span className="restore-n">2</span>
            <div className="restore-body">
              <span className="restore-label">
                {s.restoreTo}
                {found === null && <Spinner />}
              </span>
              <div className="restore-options" role="radiogroup" aria-label={s.restoreTo}>
                {steamInstall && option("steam", steamInstall.name, null, t.onboarding.games.here, { logo: steamInstall.logo, label: steamInstall.storeName })}
                {match && option("found", match.name, match.exe ?? match.install, t.onboarding.games.here)}
                {picked && option("picked", picked.split(/[\\/]/).pop() ?? picked, picked)}
                {alike.map((m) => (
                  <Fragment key={m.key}>{option(`version:${m.key}`, variantLabel(m), m.game?.exe ?? null, s.inLibrary)}</Fragment>
                ))}
                {!needsProgram && option("none", s.addWithout, null)}
              </div>
              {chosen === "steam" && (
                <div className="restore-steam">
                  <span className="muted small">{s.steamHow}</span>
                  <div className="seg seg-text steam-use" role="radiogroup" aria-label={s.steamHow}>
                    {cloudChoices && (
                      <button type="button" role="radio" aria-checked={mode === "backup"} className={mode === "backup" ? "on" : ""} title={u.backupTitle} onClick={() => setSteamMode("backup")}>
                        {u.backup}
                      </button>
                    )}
                    <button type="button" role="radio" aria-checked={mode === "sync"} className={mode === "sync" ? "on" : ""} title={cloudChoices ? u.syncTitle : u.syncNoCloudTitle} onClick={() => setSteamMode("sync")}>
                      {u.sync}
                    </button>
                  </div>
                  <Hint text={u.hint} />
                </div>
              )}
              <div className="restore-more">
                <Button small icon="folder" onClick={pickExe}>
                  {s.pickExe}
                </Button>
                <Button small icon="steam" onClick={() => setShortcuts(true)}>
                  {s.pickShortcut}…
                </Button>
                {onThisPc.filter((m) => !alike.includes(m)).map((m) => (
                  <Button key={m.key} small icon="transfer" onClick={() => onOpen(m.key)} title={t.sources.versionHint}>
                    {s.crossTo(variantLabel(m))}
                  </Button>
                ))}
              </div>
            </div>
          </div>

          <div className="restore-foot">
            <span className="caption">
              <Icon name="shield" size={14} />
              {chosen === "steam" ? (mode === "sync" ? (cloudChoices ? u.syncTitle : u.syncNoCloudTitle) : u.backupTitle) : game.source.kind === "xbox" ? s.restoreXbox : chosen === null && found ? s.restoreNeedsProgram : version ? s.restoreVersion : s.restoreSafe}
            </span>
            {chosen === "steam" ? (
              <Button kind="primary" icon={mode === "sync" ? "sync" : "cloud"} onClick={restoreSteam}>
                {mode === "sync" ? s.restoreSteamSync : s.restoreSteamBackup}
              </Button>
            ) : (
              <Button kind="primary" icon="download" disabled={chosen === null} onClick={restoreChosen} busyText={row ? importText(row.step) : t.hub.activity.restoring}>
                {t.saves.makeCurrent}
              </Button>
            )}
          </div>
        </section>

        {info?.gameBackup && (
          <div className="banner banner-info not-here">
            <Icon name="download" />
            <span>
              <b>{s.gameBackup}</b>
            </span>
            {/* The game itself is backed up: how big, from which device, when. */}
            <span className="banner-facts">
              <Stat icon="download" title={s.gameBackup}>
                {bytes(info.gameBackup.size)}
              </Stat>
              <DeviceChip name={info.gameBackup.deviceName} />
              <When at={info.gameBackup.createdAt} />
              <Button small icon="download" onClick={install}>
                {s.installFromCloud}
              </Button>
            </span>
          </div>
        )}

        <CloudDevices overview={overview} current={game.key} onChanged={onChanged} />

        {(played.length > 0 || sources.length > 0) && (
          <section className="panel">
            <div className="panel-head">
              <Icon name="clock" />
              <h3>{s.playedOn}</h3>
              <Hint text={s.playedOnHint} />
            </div>
            {sources.length > 0 && <Bars rows={sources.map(([name, secs]) => ({ key: name, label: <span className="pmark">{name}</span>, value: secs }))} format={duration} />}
            {played.length > 0 && (
              <Bars rows={played.map((d) => ({ key: d.device, label: <DeviceChip name={d.deviceName} here={d.thisDevice} />, value: d.secs }))} format={duration} />
            )}
          </section>
        )}

        <div className="tabs">
          <button className="on">{t.game.tabVersions}</button>
        </div>
        <Saves game={game} overview={overview} disabled cloudOnly onChanged={async () => undefined} onApplied={async (k) => onOpen(k)} />
      </div>

      {taking && (
        // Added already (backed up): its page opens whether Steam Cloud was turned off or not.
        <TakeOverDialog
          game={taking}
          onClose={() => {
            setTaking(null);
            void onAdded(taking.key);
          }}
          onDone={async () => {
            setTaking(null);
            await onAdded(taking.key);
          }}
        />
      )}
      {shortcuts && (
        <PickShortcut
          onClose={() => setShortcuts(false)}
          gameKey={game.key}
          onPick={(sc) => {
            setShortcuts(false);
            void restoreShortcut(sc);
          }}
        />
      )}
    </div>
  );
}

/** A non-Steam game in Steam that the scan didn't match by name: the saves are restored into it, and it keeps its shortcut. One that goes through Ludonimbus already is another game's, unless it starts this one. */
function PickShortcut({ gameKey, onClose, onPick }: { gameKey: string; onClose: () => void; onPick: (sc: ShortcutView) => void }) {
  const t = useT();
  const s = t.savelib;
  const { accounts, account, setAccount } = useAccounts();
  const [shortcuts, setShortcuts] = useState<ShortcutView[]>([]);

  useEffect(() => {
    if (account) api.steamShortcuts(account).then(setShortcuts, () => setShortcuts([]));
  }, [account]);

  const free = shortcuts.filter((x) => !x.addedKey && (!x.wrappedKey || x.wrappedKey === gameKey));
  return (
    <Modal title={s.pickShortcut} onClose={onClose}>
      <div className="row space">
        <p className="muted">{s.addText}</p>
        <AccountPicker accounts={accounts} account={account} setAccount={setAccount} />
      </div>
      {free.length === 0 && <p className="muted small">{s.noShortcuts}</p>}
      <div className="pick-list">
        {free.map((sc) => (
          <button key={sc.appid} className="pick-row" onClick={() => onPick(sc)}>
            <b>{sc.suggestedName}</b>
            <code className="path small">{sc.exe}</code>
          </button>
        ))}
      </div>
    </Modal>
  );
}
