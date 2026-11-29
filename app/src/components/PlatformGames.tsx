// "Add game → Game platforms": the games Steam, the Xbox app, Epic, GOG,
// the EA app, Ubisoft Connect, Rockstar, Amazon Games and Battle.net
// installed on this device, recognised by themselves (crates/core/src/stores,
// discover.rs). One platform at a time, picked by its logo (its program's
// own icon, crates/core/src/logos.rs; its name alone when the program isn't
// here). Steam's games keep their one control (不备份 | 备份 | 同步); the
// others are ticked and added, or added one by one.
import { useEffect, useMemo, useState } from "react";
import { api, Found, Overview, PlatformView } from "../api";
import { bytes } from "../format";
import { currentLang, useT } from "../i18n";
import { onPlatform, savesKnown, Scan, SteamOffer, useSelection } from "./addScan";
import { Stat } from "./kit";
import { RowIcon, SteamGames, useSteamApps } from "./SteamGames";
import { Button, Spinner } from "./ui";

/** The platforms, in their order, read once while the app runs. */
let platformsCache: Promise<PlatformView[]> | null = null;
function usePlatforms(): PlatformView[] | null {
  const [list, setList] = useState<PlatformView[] | null>(null);
  useEffect(() => {
    let live = true;
    platformsCache ??= api.platforms().catch(() => []);
    platformsCache.then((l) => live && setList(l));
    return () => void (live = false);
  }, []);
  return list;
}

/** A platform's logo (its program's icon), or nothing when the program isn't here. */
function PlatformLogo({ logo, size = 18 }: { logo: string | null | undefined; size?: number }) {
  const [failed, setFailed] = useState(false);
  if (!logo || failed) return null;
  return <img className="src-logo" src={logo} alt="" width={size} height={size} onError={() => setFailed(true)} />;
}

/** The platform a game belongs to, as a small tag (its logo and name), with "not installed" for saves an uninstalled game left. */
export function PlatformTag({ platform, notInstalled }: { platform: string | null; notInstalled?: boolean }) {
  const t = useT();
  const list = usePlatforms();
  const p = platform ? list?.find((x) => x.key === platform) : null;
  if (!p && !notInstalled) return null;
  return (
    <span className="ag-tag">
      {p && (
        <span className="ag-tag-main">
          <PlatformLogo logo={p.logo} size={14} />
          {p.name}
        </span>
      )}
      {notInstalled && <span className="ag-tag-state">{t.addGame.notInstalled}</span>}
    </span>
  );
}

export function PlatformGames({ scan, overview, onOpen, onScan }: { scan: Scan; overview: Overview; onOpen: (key: string) => void; onScan: () => void }) {
  const t = useT();
  const a = t.addGame;
  const platforms = usePlatforms();
  const steam = useSteamApps(overview.steamFound);
  const [picked, setPicked] = useState<string | null>(null);
  const [filter, setFilter] = useState("");
  const { selected, setSelected, toggle, allOf, selectAll } = useSelection();

  // Each platform's games but Steam's (those are the Steam list's).
  const byPlatform = useMemo(() => {
    const m = new Map<string, Found[]>();
    for (const f of scan.all) {
      if (!onPlatform(f) || f.storeGame || f.storeAppid != null || !f.platform || f.platform === "steam") continue;
      m.set(f.platform, [...(m.get(f.platform) ?? []), f]);
    }
    for (const list of m.values()) list.sort((x, y) => x.name.localeCompare(y.name, currentLang()));
    return m;
  }, [scan.all]);

  const count = (key: string) => (key === "steam" ? (steam.apps?.length ?? 0) : (byPlatform.get(key)?.length ?? 0));
  const shown = (platforms ?? []).filter((p) => count(p.key) > 0);
  const current = shown.find((p) => p.key === picked) ?? shown[0] ?? null;
  const loading = !platforms || !scan.quick || (overview.steamFound && !steam.apps);

  const games = current && current.key !== "steam" ? (byPlatform.get(current.key) ?? []) : [];
  const q = filter.trim().toLowerCase();
  const list = games.filter((f) => !q || f.name.toLowerCase().includes(q));
  const isAdded = (f: Found) => !!f.addedKey && scan.library.has(f.addedKey);
  const addable = list.filter((f) => !isAdded(f) && savesKnown(f));
  const total = current ? count(current.key) : 0;

  const pick = (key: string) => {
    setPicked(key);
    setSelected(new Set());
  };
  const addSelected = async () => {
    const chosen = scan.all.filter((f) => selected.has(f.id));
    setSelected(new Set());
    await scan.add(chosen);
  };

  if (loading && shown.length === 0) {
    return (
      <div className="center pad">
        <Spinner />
      </div>
    );
  }
  if (shown.length === 0) {
    return (
      <div className="ag-empty">
        <p className="muted">{a.platformsNone}</p>
        <Button small icon="folder" onClick={onScan}>
          {a.tabScan}
        </Button>
      </div>
    );
  }

  return (
    <div className="ag-platforms">
      <div className="ag-bar">
        <div className="ag-chips" role="tablist">
          {shown.map((p) => (
            <button key={p.key} role="tab" aria-selected={current?.key === p.key} className={`ag-chip${current?.key === p.key ? " on" : ""}`} onClick={() => pick(p.key)} title={p.name}>
              <PlatformLogo logo={p.logo} />
              <span className="ag-chip-name">{p.name}</span>
              <span className="ag-chip-count">{count(p.key)}</span>
            </button>
          ))}
          {loading && <Spinner />}
        </div>
        {total > 8 && <input className="input ag-filter" placeholder={a.filter} value={filter} onChange={(e) => setFilter(e.target.value)} />}
      </div>

      <SteamOffer scan={scan} />

      <div className="ag-pane" key={current?.key}>
        {current?.key === "steam" ? (
          <SteamGames overview={overview} onChanged={() => scan.onChanged([])} source={steam} filter={filter} />
        ) : (
          <>
            <div className="ag-list-head">
              {scan.scanning && (
                <span className="muted small ag-scanning">
                  <Spinner /> {a.findingSaves}
                </span>
              )}
              <span className="grow" />
              {addable.length > 1 && (
                <button className="link small" onClick={() => selectAll(addable)}>
                  {allOf(addable) ? a.selectNone : a.selectAll}
                </button>
              )}
            </div>
            <div className="ag-list">
              {list.map((f) => {
                const added = isAdded(f);
                const known = savesKnown(f);
                const checkable = !added && known;
                return (
                  <div key={f.id} className={`ag-row ag-row-game${selected.has(f.id) ? " picked" : ""}${added ? " added" : ""}`} onClick={() => checkable && toggle(f.id)}>
                    <span className="ag-check">{checkable && <input type="checkbox" checked={selected.has(f.id)} onChange={() => toggle(f.id)} onClick={(e) => e.stopPropagation()} />}</span>
                    <RowIcon src={f.icon} name={f.name} />
                    <span className="ag-name" title={f.exe ?? f.name}>
                      {f.name}
                    </span>
                    <span className="ag-cell">
                      <SavesState f={f} scanning={scan.scanning} added={added} />
                    </span>
                    <span className="ag-action" onClick={(e) => e.stopPropagation()}>
                      {added ? (
                        <Button small onClick={() => onOpen(f.addedKey!)}>
                          {a.view}
                        </Button>
                      ) : known ? (
                        <Button small icon="plus" onClick={() => scan.add([f])}>
                          {a.addOne}
                        </Button>
                      ) : (
                        <Button small icon="search" onClick={() => scan.setFinder(f)}>
                          {a.pickSaves}
                        </Button>
                      )}
                    </span>
                  </div>
                );
              })}
              {list.length === 0 && <p className="muted small ag-none">{a.noMatch}</p>}
            </div>
          </>
        )}
      </div>

      {selected.size > 0 && (
        <div className="scan-foot">
          <span>{a.selected(selected.size)}</span>
          <Button kind="primary" icon="plus" onClick={addSelected} busyText={a.adding}>
            {a.addN(selected.size)}
          </Button>
        </div>
      )}
    </div>
  );
}

/** How a platform game's saves stand here: added, the files found, still looking, or not known yet. */
function SavesState({ f, scanning, added }: { f: Found; scanning: boolean; added: boolean }) {
  const t = useT();
  const a = t.addGame;
  if (added) return <span className="muted small">{a.groupAddedShort}</span>;
  if (f.saveFiles > 0) {
    return (
      <span className="ag-saves">
        <Stat icon="file" title={a.localSaves(f.saveFiles)}>
          {t.library.files(f.saveFiles)}
        </Stat>
        <span className="muted small">{bytes(f.saveBytes)}</span>
      </span>
    );
  }
  if (scanning) return <Spinner />;
  return <span className="muted small">{savesKnown(f) ? a.savesNone : a.savesUnknown}</span>;
}
