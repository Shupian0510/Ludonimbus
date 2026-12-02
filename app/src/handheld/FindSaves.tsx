// Big screen: finding where a game keeps its saves, with the controller
// alone (the desktop's SaveFinder.tsx: the same suggestions, the likely one
// ticked already). A ticks, Y adds the game, X names it; below the list: a
// folder picked with the file browser, recording what changes while the game
// is played, another name to look up.
import { useEffect, useState } from "react";
import type { SaveCandidate, SaveTitle } from "../api";
import { useSaveFinder, type FinderChoice, type FinderGame } from "../components/useSaveFinder";
import { Icon, Spinner } from "../components/ui";
import { bytes, dateTime } from "../format";
import { useT } from "../i18n";
import { Browse } from "./Browse";
import { Dialog } from "./Dialog";
import { Keyboard } from "./Keyboard";
import { focusFirst, Hints, useButtons } from "./nav";

export function FindSaves({ game, onDone, onBack }: { game: FinderGame; onDone: (c: FinderChoice) => Promise<void>; onBack: () => void }) {
  const t = useT();
  const h = t.handheld;
  const f = t.saveFinder;
  const finder = useSaveFinder(game, onDone);
  const [typing, setTyping] = useState<"name" | "search" | null>(null);
  const [browsing, setBrowsing] = useState(false);
  const [adding, setAdding] = useState(false);
  useEffect(() => {
    const id = requestAnimationFrame(focusFirst);
    return () => cancelAnimationFrame(id);
  }, [finder.loading]);

  const add = async () => {
    if (adding || !finder.ready) return;
    setAdding(true);
    await finder.submit();
    setAdding(false);
  };
  useButtons({ y: () => void add(), x: () => setTyping("name"), b: onBack });

  const meta = (parts: Array<string | false | null>) => parts.filter(Boolean).join(" · ");
  const titleRow = (x: SaveTitle) => (
    <button key={x.title} data-nav className={`hh-list-row hh-find${finder.title === x.title ? " on" : ""}`} onClick={() => finder.pickTitle(x.title)} aria-pressed={finder.title === x.title}>
      <span>{finder.title === x.title ? "☑" : "☐"}</span>
      <span className="k">
        {x.title}
        <small>{meta([f.ludusavi, x.reason, x.likely && (x.files > 0 ? f.filesHere(x.files) : f.noFilesYet)])}</small>
      </span>
      {x.likely && <span className="hh-likely">{f.likely}</span>}
    </button>
  );
  const folderRow = (c: SaveCandidate) => (
    <button key={c.pattern} data-nav className={`hh-list-row hh-find${finder.picked.has(c.path) ? " on" : ""}`} onClick={() => finder.toggle(c)} aria-pressed={finder.picked.has(c.path)}>
      <span>{finder.picked.has(c.path) ? "☑" : "☐"}</span>
      <span className="k">
        <span className="mono">{c.path}</span>
        <small>{meta([c.reason, c.files > 0 ? `${t.library.files(c.files)} · ${bytes(c.bytes)}` : f.noFilesYet, c.modified && dateTime(c.modified)])}</small>
      </span>
      {c.likely && <span className="hh-likely">{f.likely}</span>}
    </button>
  );
  const rows = [...finder.titles, ...(finder.folders ?? [])];
  const likely = rows.filter((x) => x.likely);
  const others = rows.filter((x) => !x.likely);

  return (
    <>
      <main className="hh-main">
        <h2>{h.findSaves(finder.name.trim() || game.name)}</h2>
        <p className="hh-path mono">{game.exe ?? game.install}</p>
        {finder.nothing && <p className="muted">{h.findNone}</p>}
        <div className="hh-list">
          {/* The likely ones first: the rest of Ludusavi's similar names can be a long way off. */}
          {likely.map((x) => ("title" in x ? titleRow(x) : folderRow(x)))}
          {others.map((x) => ("title" in x ? titleRow(x) : folderRow(x)))}
        </div>
        {finder.loading && (
          <div className="hh-center">
            <Spinner />
          </div>
        )}
        {finder.big && <p className="hh-warn">{f.big}</p>}
        <div className="hh-row">
          <button data-nav onClick={() => setBrowsing(true)}>
            <Icon name="folder" size={20} /> {f.pickFolder}
          </button>
          <button data-nav onClick={() => void finder.startWatch()}>
            <Icon name="play" size={20} /> {f.watch}
          </button>
          <button data-nav onClick={() => setTyping("search")}>
            <Icon name="search" size={20} /> {h.findByName}
          </button>
        </div>
      </main>
      <Hints
        items={[
          ["a", h.tick],
          ["y", adding ? h.adding : finder.ready ? f.add : f.nothingPicked],
          ["x", h.rename],
          ["b", h.back],
        ]}
      />
      {finder.watching && (
        <Dialog
          title={f.watch}
          onClose={() => void finder.stopWatch()}
          buttons={[{ b: "a", label: f.done, onPress: () => void finder.stopWatch() }]}
        >
          <p>{h.findWatching}</p>
        </Dialog>
      )}
      {browsing && (
        <Browse
          title={f.pickTitle}
          mode="folder"
          start={game.install}
          onCancel={() => setBrowsing(false)}
          onPick={(p) => {
            setBrowsing(false);
            finder.addFolder(p);
          }}
        />
      )}
      {typing && (
        <Keyboard
          title={typing === "name" ? f.name : f.searchPlaceholder}
          value={typing === "name" ? finder.name : ""}
          onChange={() => undefined}
          onCancel={() => setTyping(null)}
          onDone={(v) => {
            setTyping(null);
            if (typing === "name") finder.setName(v);
            else void finder.search(v);
          }}
        />
      )}
    </>
  );
}
