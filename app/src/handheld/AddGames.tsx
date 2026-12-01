// Big screen: adding games with a controller (the desktop's 「添加游戏」,
// reduced to what needs no typing): the quick scan's games that aren't in
// the library, ticked with A and added together with Y. Choosing programs,
// folders and save locations stays in the desktop view.
import { useEffect, useState } from "react";
import { api, errorText, type Found } from "../api";
import { forgetScan, quickScan } from "../cloudImport";
import { usePlatforms } from "../components/Platforms";
import { Spinner, useUi } from "../components/ui";
import { msg, useT } from "../i18n";
import { focusFirst, Hints, useButtons } from "./nav";

export function AddGames({ onDone, onBack, onMenu }: { onDone: () => Promise<void>; onBack: () => void; onMenu: () => void }) {
  const t = useT();
  const h = t.handheld;
  const ui = useUi();
  const [found, setFound] = useState<Found[] | null>(null);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [adding, setAdding] = useState(false);
  const platforms = usePlatforms();
  const where = (f: Found) => f.emulator ?? f.adapterName ?? platforms?.find((x) => x.key === f.platform)?.name ?? f.platform ?? f.source;
  useEffect(() => {
    quickScan().then(
      (list) => setFound(list.filter((f) => !f.addedKey && !f.registryOnly && !f.notInstalled && (f.saves.length > 0 || f.ludusaviTitle || f.adapter))),
      (e) => {
        ui.toast(errorText(e), "bad");
        setFound([]);
      },
    );
  }, []);
  useEffect(() => {
    const id = requestAnimationFrame(focusFirst);
    return () => cancelAnimationFrame(id);
  }, [found]);
  const toggle = (id: string) =>
    setPicked((s) => {
      const n = new Set(s);
      if (n.has(id)) n.delete(id);
      else n.add(id);
      return n;
    });
  const add = async () => {
    if (!found || picked.size === 0 || adding) return;
    setAdding(true);
    let added = 0;
    for (const f of found.filter((x) => picked.has(x.id))) {
      try {
        await api.addFound(f);
        added++;
      } catch (e) {
        ui.toast(`${f.name}: ${errorText(e)}`, "bad");
      }
    }
    forgetScan();
    setAdding(false);
    if (added > 0) ui.toast(msg().handheld.added(added), "ok");
    await onDone();
  };
  useButtons({ y: () => void add(), b: onBack, start: onMenu });

  return (
    <>
      <main className="hh-main">
        <p className="muted hh-intro">{h.addIntro}</p>
        {found === null ? (
          <div className="hh-center">
            <Spinner />
          </div>
        ) : found.length === 0 ? (
          <p className="hh-center muted">{h.addNothing}</p>
        ) : (
          <div className="hh-list">
            {found.map((f) => (
              <button key={f.id} data-nav className={`hh-list-row${picked.has(f.id) ? " on" : ""}`} onClick={() => toggle(f.id)} aria-pressed={picked.has(f.id)}>
                {picked.has(f.id) ? "☑ " : "☐ "}
                {f.name}
                <span className="muted"> · {where(f)}</span>
              </button>
            ))}
          </div>
        )}
      </main>
      <Hints
        items={[
          ["a", h.tick],
          ["y", adding ? h.adding : h.addPicked(picked.size)],
          ["start", h.menu],
          ["b", h.back],
        ]}
      />
    </>
  );
}
