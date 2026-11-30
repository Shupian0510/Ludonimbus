// 「添加游戏」, right after one game was added (docs/ui-design.md, section
// 3): what's left to set for it, one row each, in the order a player needs
// them. Its saves (where they are and how they were found, the files here
// now), Steam (starting it from Steam is what syncs it by itself), its cover
// (picked automatically in the background; changed here). Each row says
// where it stands and has at most one button; 「完成」 opens the game.
import { useState } from "react";
import { type Overview, type StatusReport } from "../api";
import { bytes } from "../format";
import { useT } from "../i18n";
import { AddToSteam } from "./AddToSteam";
import { ArtPicker } from "./ArtPicker";
import { GameTag, savesKnown, steamable } from "./Games";
import { Stat } from "./kit";
import { Cover } from "./Library";
import { Button, Hint, Icon, Spinner } from "./ui";

/** One row: what it is about, where it stands (done or still to do), and its one button. */
function Step({ icon, title, done, children, action }: { icon: string; title: string; done: boolean | null; children: React.ReactNode; action?: React.ReactNode }) {
  return (
    <div className={`ngs-step${done === false ? " todo" : ""}`}>
      <span className={`ngs-state${done ? " ok" : done === false ? " todo" : ""}`} aria-hidden>
        <Icon name={done ? "check" : done === false ? "arrow" : icon} size={14} />
      </span>
      <span className="ngs-title">
        <Icon name={icon} size={15} />
        {title}
      </span>
      <span className="ngs-body">{children}</span>
      <span className="ngs-action">{action}</span>
    </div>
  );
}

export function NewGameSetup({
  gameKey,
  overview,
  check,
  onChanged,
  onMore,
  onDone,
}: {
  gameKey: string;
  overview: Overview;
  /** The game's last check (its saves here), once the app made it. */
  check?: StatusReport;
  onChanged: (keys: string[]) => void | Promise<void>;
  /** Back to the list, to add another game. */
  onMore: () => void;
  /** Done: close 「添加游戏」 and open the game. */
  onDone: () => void;
}) {
  const t = useT();
  const s = t.addGame.setup;
  const g = overview.games.find((x) => x.key === gameKey);
  const [pane, setPane] = useState<"steam" | "art" | null>(null);

  if (!g) {
    return (
      <div className="center pad">
        <Spinner />
      </div>
    );
  }

  if (pane === "steam") {
    return (
      <div className="ngs">
        <button className="link" onClick={() => setPane(null)}>
          {t.addGame.back}
        </button>
        <h3>{t.game.addSteamTitle(g.name)}</h3>
        <AddToSteam
          games={[{ key: g.key, name: g.name }]}
          onCancel={() => setPane(null)}
          onDone={async (keys) => {
            setPane(null);
            await onChanged(keys);
          }}
        />
      </div>
    );
  }
  if (pane === "art") {
    return (
      <div className="ngs">
        <button className="link" onClick={() => setPane(null)}>
          {t.addGame.back}
        </button>
        <h3>{t.game.artTitle(g.name)}</h3>
        <ArtPicker gameKey={g.key} name={g.name} current={g.art} deviceName={overview.deviceName} sgdb={g.artGame} onApplied={() => void onChanged([])} />
      </div>
    );
  }

  const known = savesKnown(g);
  const savesFrom = g.adapterName ? s.byRule(g.adapterName) : g.ludusaviTitle ? s.byLudusavi(g.ludusaviTitle) : s.byYou;
  const canSteam = steamable(g);

  return (
    <div className="ngs">
      <div className="ngs-head">
        <span className="sync-thumb ngs-cover">
          <Cover name={g.name} cover={g.art.cover} />
        </span>
        <span className="ngs-head-text">
          <span className="ngs-added">
            <Icon name="check" size={14} />
            {s.added}
          </span>
          <b>{g.name}</b>
          <GameTag game={g} />
        </span>
      </div>

      <div className="ngs-steps">
        <Step icon="file" title={s.saves} done={known}>
          {known ? (
            <>
              <span>{savesFrom}</span>
              {/* The app's check of it (shown once it is in; nothing while it isn't). */}
              {check &&
                (check.localFiles > 0 ? (
                  <Stat icon="file" title={t.kit.localSaves(check.localFiles, bytes(check.localSize))}>
                    {bytes(check.localSize)}
                  </Stat>
                ) : (
                  <span className="muted small">{s.noSavesYet}</span>
                ))}
            </>
          ) : (
            <>
              <span>{s.savesUnknown}</span>
              <Hint text={s.savesUnknownHint} />
            </>
          )}
        </Step>

        <Step
          icon="steam"
          title="Steam"
          done={g.steam || g.store ? true : canSteam ? false : null}
          action={
            canSteam && (
              <Button small icon="steam" onClick={() => setPane("steam")}>
                {t.game.addSteam}
              </Button>
            )
          }
        >
          {g.store ? (
            <span>{s.steamOwn}</span>
          ) : g.steam ? (
            <span>{s.inSteam}</span>
          ) : canSteam ? (
            <>
              <span>{s.steamWhy}</span>
              <Hint text={t.addToSteam.introHint} />
            </>
          ) : (
            <span className="muted small">{g.health.state === "noSteam" ? t.addToSteam.noSteam : s.noProgram}</span>
          )}
        </Step>

        <Step
          icon="image"
          title={s.cover}
          done={g.art.cover ? true : null}
          action={
            <Button small kind="ghost" icon="image" onClick={() => setPane("art")}>
              {g.art.cover ? s.coverChange : s.coverPick}
            </Button>
          }
        >
          {g.art.cover ? <span>{s.coverDone}</span> : <span className="muted small">{s.coverLooking}</span>}
        </Step>
      </div>

      <div className="ngs-foot">
        <button type="button" className="link small" onClick={onMore}>
          {s.more}
        </button>
        <span className="grow" />
        <Button kind="primary" icon="check" onClick={onDone}>
          {s.done}
        </Button>
      </div>
    </div>
  );
}
