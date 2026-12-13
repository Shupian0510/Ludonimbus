#!/usr/bin/env node
// Linux in latest.json, the file in-app updates read: what each architecture
// downloads, with its signature. The Windows job writes the rest
// (updater-manifest.ps1). Used by .github/workflows/release.yml.
//
//   node scripts/updater-linux.mjs latest.json https://github.com/…/releases/download/v1.2.0 Ludonimbus-1.2.0-*
//
// ARM has two entries. 1.2.0 and later look for `linux-aarch64-v2` (updater.rs,
// and the Decky panel: main.py): the AppImage. 1.1.1 and older look for
// `linux-aarch64`. In DroidDeck those would write the AppImage over their
// program and no longer open, so they get a file that puts the AppImage where
// it belongs once they have written and started it (core::old_update).
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { basename } from "node:path";

// By what a file's name ends with.
const ENTRIES = {
  "-x86_64.AppImage": "linux-x86_64",
  "-aarch64.AppImage": "linux-aarch64-v2",
  "-aarch64.in-app-update": "linux-aarch64",
};

const [file, from, ...downloads] = process.argv.slice(2);
if (!downloads.length || !from.startsWith("https://")) {
  console.error("usage: node scripts/updater-linux.mjs latest.json <where the files are downloaded from> <file>...");
  process.exit(2);
}
const list = JSON.parse(readFileSync(file, "utf8"));
for (const download of downloads) {
  const name = basename(download);
  const entry = Object.keys(ENTRIES).find((end) => name.endsWith(end));
  if (!entry || !existsSync(download)) throw new Error(`${download}: not there, or not a file for in-app updates`);
  if (!existsSync(`${download}.sig`)) {
    console.warn(`${name} isn't signed: no in-app updates to it`);
    continue;
  }
  list.platforms[ENTRIES[entry]] = { signature: readFileSync(`${download}.sig`, "utf8").trim(), url: `${from}/${name}` };
}
writeFileSync(file, `${JSON.stringify(list, null, 2)}\n`);
console.log(Object.entries(list.platforms).map(([entry, { url }]) => `${entry}  ${url}`).join("\n"));
