// Browser preview only: `?scene=<name>` opens a page, dialog or state
// directly, so scripts/docs-screenshots.ps1 can capture every screen of the
// documentation site. Never active inside the app.
import { inTauri } from "./api";

export function scene(): string | null {
  if (inTauri) return null;
  return new URLSearchParams(location.search).get("scene");
}

export function sceneIs(...names: string[]): boolean {
  const s = scene();
  return !!s && names.includes(s);
}

/** Scenes that show a game page, and which sample game. */
export const SCENE_GAME: Record<string, string> = {
  "game-detail": "zelda-oot-longshot",
  "game-detail-steam": "zelda-oot-longshot",
  "game-detail-conflict": "bloodborne-lantern",
  // The other things a conflict can be (mock.ts `mockConflicts`; `handheld-conflict…` on the big screen, `prompt-conflict…` before a launch).
  "game-detail-conflict-apart": "bloodborne-lantern",
  "game-detail-conflict-none": "bloodborne-lantern",
  "game-detail-conflict-anew": "bloodborne-lantern",
  "game-detail-conflict-unsure": "bloodborne-lantern",
  "game-detail-conflict-older": "bloodborne-lantern",
  // A folder the game keeps saves in is gone, the others are here.
  "game-detail-missing": "zelda-oot-longshot",
  "game-detail-pending": "zelda-oot-longshot",
  // The cloud's newest save comes from a folder this device doesn't have: the notice that asks where saves go here.
  "game-detail-unplaced": "celeste",
  versions: "zelda-oot-longshot",
  "save-sources": "celeste",
  "game-newer": "celeste",
  // The save migration screen, opened on the newer progress of another version.
  migrate: "celeste",
  "migrate-xbox": "denshattack-xbox",
  "migrate-pick": "denshattack-xbox",
  "cloud-game": "hollow-knight",
  // A Switch's saves, and the game's recompilation (which keeps the very same files) in the library; without it.
  "cloud-game-recomp": "mhgu-switch",
  "cloud-game-switch": "mhgu-switch",
  "game-settings": "zelda-oot-longshot",
  "art-picker": "fe-fortunes-weave",
  "game-screenshots": "zelda-oot-longshot",
  "game-achievements": "bloodborne-lantern",
  "game-files": "fe-fortunes-weave",
  "game-steam-settings": "slay-the-spire",
  // Steam zeroed the shortcut's playtime: the offer to put it back.
  "game-steam-playtime": "zelda-oot-longshot",
  // The library's own samples (mock.ts `libraryExtras`): a Steam game set to 「不备份」, and the Steam
  // version of a game whose Xbox version was added first, opened as the current one.
  "game-not-backed-up": "elden-ring",
  "game-current-version": "denshattack-2",
};

/** Settings scenes and the section they scroll to. */
export const SCENE_SETTINGS: Record<string, string | null> = {
  settings: null,
  "settings-cloud": "settings-cloud",
  "settings-cloud-google": "settings-cloud",
  "settings-cloud-folder": "settings-cloud",
  "settings-cloud-migrate": "settings-cloud",
  "settings-cloud-webdav": "cloud-webdav",
  "settings-cloud-nutstore": "cloud-nutstore",
  "settings-cloud-s3": "cloud-s3",
  "settings-cloud-quark": "cloud-quark",
  "settings-language": "settings-language",
  "settings-devices": "settings-devices",
  "settings-sgdb": "settings-sgdb",
  "settings-steam": "settings-steam",
  "settings-steam-plugin": "settings-steam-plugin",
  // Settings → Steam: the collections, with where each shows.
  "settings-collections": "settings-collections",
  "settings-achievements": "settings-achievements",
  "settings-accounts": "settings-xbox",
  "settings-speed": "settings-speed",
  // Big screen & Switch as on Linux: the Decky plugin and the background service.
  "settings-linux": "settings-handheld",
  // The same in DroidDeck, with its Decky Loader and without it: Install puts the plugin straight in.
  "settings-droiddeck": "settings-handheld",
  "settings-droiddeck-noloader": "settings-handheld",
  // The Switch panel: a paired Switch with direct cloud access.
  "settings-switch": "settings-switch",
  // Settings → About with the report dialog open.
  report: "settings-about",
};

/** "Add game" scenes and their tab. */
export const SCENE_ADD: Record<string, "platforms" | "emulators" | "others"> = {
  "add-game-platforms": "platforms",
  "add-game-setup": "platforms",
  "add-game-scan": "others",
  "add-game-scan-folder": "others",
  "add-game-manual": "others",
  "save-finder": "others",
  "add-to-steam": "others",
  "add-game-emulator": "emulators",
  "add-game-emulator-games": "emulators",
  "add-game-file": "others",
};
