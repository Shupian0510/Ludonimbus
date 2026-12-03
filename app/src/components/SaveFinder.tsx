import { useState } from "react";
import { api, SaveCandidate } from "../api";
import { bytes } from "../format";
import { msg, useT } from "../i18n";
import { pcgwSaves } from "../links";
import { Pill, Stat, When } from "./kit";
import { Alert, Badge, Button, Hint, Icon, PathField, Spinner } from "./ui";
import { ReportDialog } from "./ReportDialog";
import { useSaveFinder, type FinderChoice, type FinderGame } from "./useSaveFinder";

export type { FinderChoice, FinderGame };

/** A few of the files a folder holds, as names. */
function Samples({ names }: { names: string[] }) {
  return (
    <>
      {names.slice(0, 3).map((n) => (
        <code key={n} className="sample">
          {n}
        </code>
      ))}
    </>
  );
}

/** Folders that may hold saves, each with a checkbox. */
export function SaveCandidates({ list, isPicked, onToggle }: { list: SaveCandidate[]; isPicked: (path: string) => boolean; onToggle: (c: SaveCandidate) => void }) {
  const t = useT();
  const f = t.saveFinder;
  return (
    <>
      {list.map((c) => (
        <label key={c.pattern} className={`finder-item${isPicked(c.path) ? " picked" : ""}`}>
          <input type="checkbox" checked={isPicked(c.path)} onChange={() => onToggle(c)} />
          <div className="add-info">
            <div className="row">
              <code className="path small">{c.path}</code>
              {!c.pattern.endsWith("/**") && <code className="sample">{c.pattern.split("/").pop()}</code>}
              {c.likely && <Pill tone="ok">{f.likely}</Pill>}
            </div>
            <span className="add-facts">
              <span className="reason-tag">{c.reason}</span>
              {c.files > 0 ? (
                <>
                  <Stat icon="file">{t.library.files(c.files)}</Stat>
                  <span className="stat">{bytes(c.bytes)}</span>
                </>
              ) : (
                <span className="muted small">{f.noFilesYet}</span>
              )}
              {c.modified && (
                <Stat icon="clock" title={f.modifiedTitle}>
                  <When at={c.modified} />
                </Stat>
              )}
              <Samples names={c.sample} />
            </span>
          </div>
        </label>
      ))}
    </>
  );
}

/**
 * "Find the saves": one list of suggestions for a game whose save location
 * Ludonimbus doesn't know yet (its entry in Ludusavi's database, what its
 * engine and Steam say, folders named like it), best first, to tick. Nothing
 * is used until the user ticks it and adds the game.
 */
export function SaveFinder({
  game,
  onBack,
  onDone,
  submitText,
  onChangeExe,
}: {
  game: FinderGame;
  onBack: () => void;
  onDone: (c: FinderChoice) => Promise<void>;
  submitText?: string;
  /** Lets the user pick the game's program again. */
  onChangeExe?: (exe: string) => void;
}) {
  const t = useT();
  const f = t.saveFinder;
  const finder = useSaveFinder(game, onDone);
  const { name, setName, title, picked, watching, nothing } = finder;
  const [query, setQuery] = useState("");
  const [reporting, setReporting] = useState(false);
  const search = () => finder.search(query);

  const pickManual = async () => {
    const start = game.install ?? (game.exe ? game.exe.replace(/[\\/][^\\/]*$/, "") : null);
    const dir = await api.pickFolder(msg().saveFinder.pickTitle, start);
    if (dir) finder.addFolder(dir);
  };

  return (
    <div className="finder">
      <button className="link" onClick={onBack}>
        {f.backToList}
      </button>
      <div className="form compact">
        <label>
          <span>{f.name}</span>
          <input className="input" value={name} placeholder={title ?? f.namePlaceholder} onChange={(e) => setName(e.target.value)} />
        </label>
        {(game.exe || onChangeExe) && (
          <div className="field">
            <span>{f.program}</span>
            <PathField
              path={game.exe}
              empty={f.noProgram}
              onPick={
                onChangeExe &&
                (async () => {
                  const exe = await api.pickExe(game.exe ?? game.install);
                  if (exe) onChangeExe(exe);
                })
              }
              pickText={game.exe ? undefined : t.game.pickExe}
            />
          </div>
        )}
      </div>

      <section className="finder-section">
        <h4>
          {f.title} <Hint text={f.titleHint} />
        </h4>
        {finder.titles.map((x) => (
          <label key={x.title} className={`finder-item${title === x.title ? " picked" : ""}`}>
            <input type="checkbox" checked={title === x.title} onChange={() => finder.pickTitle(x.title)} />
            <div className="add-info">
              <div className="row">
                <b>{x.title}</b>
                <Badge tone="info">{f.ludusavi}</Badge>
                {x.likely && <Pill tone="ok">{f.likely}</Pill>}
              </div>
              <span className="add-facts">
                <span className="reason-tag">{x.reason}</span>
                {x.likely &&
                  (x.files > 0 ? (
                    <Stat icon="file" title={f.filesHere(x.files)}>
                      {t.library.files(x.files)}
                    </Stat>
                  ) : (
                    <span className="muted small">{f.noFilesYet}</span>
                  ))}
              </span>
            </div>
          </label>
        ))}
        {finder.folders && <SaveCandidates list={finder.folders} isPicked={(p) => picked.has(p)} onToggle={finder.toggle} />}
        {finder.loading && <Spinner />}
        {nothing && (
          <Alert tone="warn" hint={f.noneHint}>
            {f.none}
          </Alert>
        )}
        {watching && (
          <Alert
            tone="info"
            icon={null}
            action={
              <Button small kind="primary" icon="check" onClick={finder.stopWatch}>
                {f.done}
              </Button>
            }
          >
            <span className="alert-working">
              <span className="spinner" />
              {f.watching}
            </span>
          </Alert>
        )}
        <div className="row">
          <input className="input" value={query} placeholder={f.searchPlaceholder} onChange={(e) => setQuery(e.target.value)} onKeyDown={(e) => e.key === "Enter" && search()} />
          <button className="icon-btn" title={t.art.search} aria-label={t.art.search} onClick={search}>
            <Icon name="search" size={16} />
          </button>
        </div>
        <div className="row">
          {!watching && (
            <>
              <Button small icon="play" onClick={finder.startWatch}>
                {f.watch}
              </Button>
              <Hint text={f.watchHint(!!game.exe)} />
            </>
          )}
          <Button small icon="folder" onClick={pickManual}>
            {f.pickFolder}
          </Button>
          {(title ?? name).trim() && (
            <button className="link small" onClick={() => api.openPath(pcgwSaves(title ?? name)).catch(() => undefined)}>
              {f.pcgw}
            </button>
          )}
          {nothing && (
            <button className="link small" onClick={() => setReporting(true)}>
              {t.report.notFound}
            </button>
          )}
        </div>
        {reporting && <ReportDialog kind="saveNotFound" note={finderNote(game, name)} onClose={() => setReporting(false)} />}
      </section>

      <div className="finder-foot">
        <span className="muted small">{picked.size > 0 ? f.picked(picked.size) : title ? f.usingLudusavi(title) : f.nothingPicked}</span>
        {finder.big && <span className="health health-warn small">{f.big}</span>}
        <Button kind="primary" icon="plus" onClick={finder.submit} disabled={!finder.ready}>
          {submitText ?? f.add}
        </Button>
      </div>
    </div>
  );
}

/** What a report about saves not found says of the game (paths lose the user's name in core report::redact). */
function finderNote(game: FinderGame, name: string): string {
  return [`- game: ${name.trim() || game.name}`, game.exe ? `- program: ${game.exe}` : "", game.install ? `- install: ${game.install}` : ""].filter(Boolean).join("\n");
}
