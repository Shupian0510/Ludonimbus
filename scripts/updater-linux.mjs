#!/usr/bin/env node
// Linux in latest.json, the file in-app updates read: each architecture's
// signed AppImage. The Windows job writes the rest (updater-manifest.ps1).
// Used by .github/workflows/release.yml.
//
//   node scripts/updater-linux.mjs latest.json https://github.com/…/releases/download/v1.2.0 Ludonimbus-1.2.0-*.AppImage
//
// ARM has two entries. 1.2.0 and later look for `linux-aarch64-v2` (updater.rs,
// and the Decky panel: main.py). 1.1.1 and older look for `linux-aarch64`; in
// DroidDeck they would write the new AppImage over their program and no longer
// open (docs/development.md), so there is none for them. What they find there
// isn't a web address: they say that there is a new version, and pressing
// Update downloads and changes nothing but shows it, word for word:
// "Update failed: builder error for url (please-update-by-hand: …)".
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { basename } from "node:path";

const ENTRY = { x86_64: "linux-x86_64", aarch64: "linux-aarch64-v2" };
// ASCII only, without "?" and "#": anything else isn't shown as it is written.
const BY_HAND = "please-update-by-hand: in DroidDeck's list of apps, or with the new AppImage from github.com/Shupian0510/Ludonimbus/releases";

const [file, from, ...images] = process.argv.slice(2);
if (!images.length || !from.startsWith("https://")) {
  console.error("usage: node scripts/updater-linux.mjs latest.json <where the files are downloaded from> <AppImage>...");
  process.exit(2);
}
const list = JSON.parse(readFileSync(file, "utf8"));
for (const image of images) {
  const name = basename(image);
  const arch = name.match(/-([^-]+)\.AppImage$/)?.[1];
  if (!ENTRY[arch]) throw new Error(`${name}: not an AppImage of x86_64 or aarch64`);
  if (!existsSync(`${image}.sig`)) {
    console.warn(`${name} isn't signed: no in-app updates to it`);
    continue;
  }
  list.platforms[ENTRY[arch]] = { signature: readFileSync(`${image}.sig`, "utf8").trim(), url: `${from}/${name}` };
  if (arch === "aarch64") list.platforms["linux-aarch64"] = { signature: "", url: BY_HAND };
}
writeFileSync(file, `${JSON.stringify(list, null, 2)}\n`);
console.log(Object.entries(list.platforms).map(([entry, { url }]) => `${entry}  ${url}`).join("\n"));
