// The game page's playtime panel (docs/ui-design.md): where the game's time
// comes from — each platform's own clock (Steam, Epic, Xbox kept for the
// account; an emulator's on its device), Ludonimbus's own sessions, the
// devices — and the fixes when something is counted wrongly or missed: a
// clock that isn't the game's left out of the total, a title of its
// platform counted that Ludonimbus didn't match (core playfix.rs). The
// corrections go to the game's other devices with its card.
import { useEffect, useMemo, useState } from "react";
import { api, errorText } from "../api";
import type { PlaytimeBreakdown, PlaytimeCandidate, PlaytimeClock, PlaytimeLinkSource } from "../bindings";
import { duration } from "../format";
import { useT } from "../i18n";
import { Bars } from "./kit";
import { Button, Drawer, Hint, Icon, Spinner, useUi } from "./ui";

export function PlaytimePanel({ gameKey, onClose, onChanged }: { gameKey: string; onClose: () => void; onChanged: () => void }) {
  const t = useT();
  const p = t.playtimePanel;
  const ui = useUi();
  const [detail, setDetail] = useState<PlaytimeBreakdown | null>(null);
  const [sources, setSources] = useState<PlaytimeLinkSource[]>([]);
  /** The platform whose titles are being looked through (「漏算了？」). */
  const [browsing, setBrowsing] = useState<string | null>(null);
  const [candidates, setCandidates] = useState<PlaytimeCandidate[] | null>(null);
  const [query, setQuery] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    api.playtimeDetail(gameKey).then(setDetail, (e) => ui.toast(errorText(e), "bad"));
    api.playtimeSources(gameKey).then(setSources, () => undefined);
  }, [gameKey]);
  useEffect(() => {
    if (!browsing) return;
    setCandidates(null);
    api.playtimeCandidates(gameKey, browsing).then(setCandidates, (e) => {
      ui.toast(errorText(e), "bad");
      setCandidates([]);
    });
  }, [browsing, gameKey, detail?.totalSecs]);

  const change = async (f: () => Promise<PlaytimeBreakdown>, said: string) => {
    setBusy(true);
    try {
      setDetail(await f());
      ui.toast(said);
      onChanged();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };

  const titleOf = (source: string, title: string, name: string | null) => name ?? p.titleId(source, title);
  const shown = useMemo(() => {
    const q = query.trim().toLowerCase();
    return (candidates ?? []).filter((c) => !q || c.title.toLowerCase().includes(q) || (c.name ?? "").toLowerCase().includes(q)).slice(0, 80);
  }, [candidates, query]);

  const clockRow = (c: PlaytimeClock) => (
    <div key={c.id} className={`pt-row${c.excluded ? " off" : ""}`}>
      <div className="pt-what">
        <b>{c.name}</b>
        <span className="pt-title" title={c.title}>
          {titleOf(c.source, c.title, c.titleName)}
        </span>
        <span className="muted small">{c.device ? p.onDevice(c.device) : p.forAccount}</span>
        {c.linked && <span className="pt-tag">{p.linkedTag}</span>}
        {c.excluded && <span className="pt-tag off">{p.leftOutTag}</span>}
      </div>
      <span className="pt-time">{duration(c.secs)}</span>
      {c.linked ? (
        <Button small kind="ghost" disabled={busy} onClick={() => change(() => api.playtimeLink(gameKey, c.source, c.title, false), p.unlinked)}>
          {p.unlink}
        </Button>
      ) : (
        <Button
          small
          kind="ghost"
          disabled={busy}
          title={c.excluded ? undefined : p.leaveOutTitle}
          onClick={() => change(() => api.playtimeExclude(gameKey, c.id, !c.excluded), c.excluded ? p.countedAgain : p.leftOut)}
        >
          {c.excluded ? p.countAgain : p.leaveOut}
        </Button>
      )}
    </div>
  );

  return (
    <Drawer title={p.title} onClose={onClose} busy={busy} width={560} className="playtime-panel">
      {!detail ? (
        <Spinner />
      ) : (
        <div className="pt">
          <div className="pt-total">
            <Icon name="clock" size={18} />
            <b>{duration(detail.totalSecs)}</b>
            <Hint text={p.hint} />
          </div>

          <section>
            <h4>{p.sources}</h4>
            {detail.clocks.length === 0 && detail.trackedSecs === 0 && <p className="muted small">{p.nothing}</p>}
            {detail.clocks.map(clockRow)}
            {detail.trackedSecs > 0 && (
              <div className="pt-row">
                <div className="pt-what">
                  <b>Ludonimbus</b>
                  <span className="pt-title">{p.tracked}</span>
                  <Hint text={p.trackedHint} />
                </div>
                <span className="pt-time">{duration(detail.trackedSecs)}</span>
                <span />
              </div>
            )}
          </section>

          {detail.devices.length > 0 && (
            <section>
              <h4>
                {p.devices} <Hint text={p.devicesHint} />
              </h4>
              <Bars rows={detail.devices.map((d) => ({ key: d.device, label: d.thisDevice ? `${d.deviceName} · ${p.thisDevice}` : d.deviceName, value: d.secs }))} format={duration} />
            </section>
          )}

          <section>
            <h4>
              {p.missing} <Hint text={p.missingHint} />
            </h4>
            {sources.length === 0 ? (
              <p className="muted small">{p.noSources}</p>
            ) : (
              <div className="pt-sources">
                {sources.map((s) => (
                  <button key={s.source} type="button" className={`chip${browsing === s.source ? " on" : ""}`} onClick={() => setBrowsing(browsing === s.source ? null : s.source)}>
                    {s.name}
                  </button>
                ))}
              </div>
            )}
            {browsing && (
              <div className="pt-browse">
                <input className="input" value={query} placeholder={p.search} onChange={(e) => setQuery(e.target.value)} />
                {!candidates ? (
                  <Spinner />
                ) : shown.length === 0 ? (
                  <p className="muted small">{p.noTitles}</p>
                ) : (
                  shown.map((c) => (
                    <div key={`${c.source}:${c.title}`} className="pt-row">
                      <div className="pt-what">
                        <span className="pt-title" title={c.title}>
                          {titleOf(c.source, c.title, c.name)}
                        </span>
                        {c.name && <span className="muted small mono">{c.title}</span>}
                      </div>
                      <span className="pt-time">{duration(c.secs)}</span>
                      <Button small disabled={busy} onClick={() => change(() => api.playtimeLink(gameKey, c.source, c.title, true), p.linked(titleOf(c.source, c.title, c.name)))}>
                        {p.add}
                      </Button>
                    </div>
                  ))
                )}
              </div>
            )}
          </section>
        </div>
      )}
    </Drawer>
  );
}
