#!/usr/bin/env node
// A release's download links and install guides, one row per platform: the
// same in the GitHub Release text (release.yml appends the block this prints
// after the notes) and in the Discord posts (discord-release.mjs). The file
// names are the ones release.yml publishes.
//
//   node scripts/release-downloads.mjs --version 1.0.1 [--repo Shupian0510/Ludonimbus]
import { pathToFileURL } from "node:url";

const DOCS = "https://shupian0510.github.io/Ludonimbus/";
const NX_RELEASES = "https://github.com/Shupian0510/Ludonimbus-NX/releases/latest";

/** A page of the documentation site: Chinese at the root, English under /en/. */
export function docs(lang, page, anchor = "") {
  return `${DOCS}${lang === "en" ? "en/" : ""}${page}${anchor ? `#${anchor}` : ""}`;
}

/** The install guide, at a platform's section. */
export const guide = (lang, anchor = "") => docs(lang, "guide/install.html", anchor);

/** One row per platform: its names, the file and its link, its install guide (by language). */
export function downloads(repo, version) {
  const file = (name) => ({ name, url: `https://github.com/${repo}/releases/download/v${version}/${name}` });
  const at = (anchor) => ({ zh: guide("zh", anchor), en: guide("en", anchor) });
  return [
    { zh: "Windows 10 / 11（64 位）", en: "Windows 10 / 11 (64-bit)", short: "Windows", ...file(`Ludonimbus_${version}_x64-setup.exe`), howto: at("windows") },
    { zh: "Linux（x86-64）、Steam Deck", en: "Linux (x86-64), Steam Deck", short: "Linux / Steam Deck", ...file(`Ludonimbus-${version}-x86_64.AppImage`), howto: at("linux") },
    { zh: "Linux（ARM64）、DroidDeck", en: "Linux (ARM64), DroidDeck", short: "ARM64 / DroidDeck", ...file(`Ludonimbus-${version}-aarch64.AppImage`), howto: at("droiddeck") },
    {
      zh: "Decky 插件（应用里一键安装；这是手动安装用的）",
      en: "Decky plugin (one click in the app; this is for installing by hand)",
      short: "Decky",
      ...file("Ludonimbus-decky.zip"),
      howto: { zh: docs("zh", "platforms/linux.html", "decky"), en: docs("en", "platforms/linux.html", "decky") },
    },
    { zh: "Switch（Atmosphère）", en: "Switch (Atmosphère)", short: "Switch", name: "ludonimbus.nro (Ludonimbus-NX)", url: NX_RELEASES, howto: at("switch") },
  ];
}

/** The block for the GitHub Release text, in both languages. */
export function markdown(repo, version) {
  const rows = downloads(repo, version).map((d) => `| ${d.zh}<br>${d.en} | [${d.name}](${d.url}) | [中文](${d.howto.zh}) · [English](${d.howto.en}) |`);
  return [
    "### 下载 / Downloads",
    "",
    "| 设备 / Device | 下载 / Download | 安装说明 / How to install |",
    "|---|---|---|",
    ...rows,
    "",
    `全部安装说明 / All install guides: [中文](${guide("zh")}) · [English](${guide("en")})`,
    "",
    "已经装了 Ludonimbus：在应用里一键更新。/ Already have Ludonimbus? Update from within the app with one click.",
    "",
    `DroidDeck 和 ARM64 电脑上的 1.1.1 和更早的版本要[手动更新一次](${docs("zh", "platforms/linux.html", "droiddeck")})。/ Version 1.1.1 and older in DroidDeck and on ARM64 PCs need [one update by hand](${docs("en", "platforms/linux.html", "droiddeck")}).`,
  ].join("\n");
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const arg = (name) => {
    const i = process.argv.indexOf(name);
    return i > 0 ? process.argv[i + 1] : undefined;
  };
  const version = String(arg("--version") ?? "").replace(/^v/, "");
  const repo = arg("--repo") ?? "Shupian0510/Ludonimbus";
  if (!/^\d+\.\d+\.\d+([-+][0-9A-Za-z.-]+)?$/.test(version) || !/^[\w.-]+\/[\w.-]+$/.test(repo)) {
    console.error("usage: node scripts/release-downloads.mjs --version 1.0.1 [--repo owner/name]");
    process.exit(2);
  }
  console.log(markdown(repo, version));
}
