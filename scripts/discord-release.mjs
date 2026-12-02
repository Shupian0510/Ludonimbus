#!/usr/bin/env node
// Posts a published release's notes to the Discord #updates channel
// (release.yml, job `discord`; docs/release-process.md).
//
//   gh release view v1.1.0 --json name,tagName,body,url > release.json
//   DISCORD_WEBHOOK_URL=... node scripts/discord-release.mjs release.json
//   node scripts/discord-release.mjs release.json --dry-run    prints the message instead
//
// The release body is CHANGELOG.md's section for the version (### 中文 and
// ### English, see release.yml) plus a code-signing footer, which is dropped.
// English comes first for the international channel, then Chinese. Each part
// is cut to fit Discord's embed limits, with a link to the full notes.
import { readFileSync } from "node:fs";

const BUDGET = 5600; // both descriptions; titles fit in the rest of Discord's 6000 characters per message
const MAX_DESCRIPTION = 4096; // Discord's limit for one embed
const COLOR = 0x38bdf8; // the logo's sky blue
const AVATAR = "https://raw.githubusercontent.com/Shupian0510/Ludonimbus/main/app/src-tauri/icons/128x128@2x.png";

const args = process.argv.slice(2);
const file = args.find((a) => !a.startsWith("--"));
const dryRun = args.includes("--dry-run");
if (!file) {
  console.error("usage: node scripts/discord-release.mjs <release.json> [--dry-run]");
  process.exit(2);
}

const release = JSON.parse(readFileSync(file, "utf8"));
const version = String(release.tagName ?? "").replace(/^v/, "");
const url = release.url;
if (!version || !url) throw new Error("release.json needs tagName and url (gh release view --json name,tagName,body,url)");

/** The notes without the "---" + code signing policy footer that release.yml appends. */
function notes(body) {
  const text = String(body ?? "").replace(/\r\n/g, "\n");
  const cut = text.lastIndexOf("\n---\n");
  return cut >= 0 && /code signing policy/i.test(text.slice(cut)) ? text.slice(0, cut) : text;
}

/** The text under each "### Heading", by heading. */
function sections(text) {
  const out = {};
  let current = null;
  for (const line of text.split("\n")) {
    const heading = line.match(/^###\s+(.+?)\s*$/);
    if (heading) {
      current = heading[1];
      out[current] = [];
    } else if (current) {
      out[current].push(line);
    }
  }
  return Object.fromEntries(Object.entries(out).map(([k, lines]) => [k, lines.join("\n").trim()]));
}

/** `text` cut at a line break to at most `max` characters, ending with `more`. */
function fit(text, max, more) {
  const chars = Array.from(text);
  if (chars.length <= max) return text;
  const room = max - Array.from(more).length - 2;
  let head = chars.slice(0, room).join("");
  const nl = head.lastIndexOf("\n");
  if (nl > room / 2) head = head.slice(0, nl);
  return `${head.trimEnd()}\n…\n${more}`;
}

const parts = sections(notes(release.body));
const english = parts.English ?? "";
const chinese = parts["中文"] ?? "";
if (!english && !chinese) throw new Error("the release body has neither ### English nor ### 中文");

// Each part gets the room it needs; when both don't fit, the shorter keeps
// what it needs (up to half) and the longer gets the rest.
const length = (s) => Array.from(s).length;
const [en, zh] = [length(english), length(chinese)];
let enMax = en;
let zhMax = zh;
if (en + zh > BUDGET) {
  const half = Math.floor(BUDGET / 2);
  if (zh <= half) enMax = BUDGET - zh;
  else if (en <= half) zhMax = BUDGET - en;
  else enMax = zhMax = half;
}

// Discord folds embeds that share a url into the first one (that's how its
// image galleries work), which would hide the Chinese part. Each part links to
// its own heading on the release page instead.
const embeds = [];
if (english) {
  embeds.push({
    title: `What's new in Ludonimbus ${version}`,
    url: `${url}#english`,
    color: COLOR,
    description: fit(english, Math.min(enMax, MAX_DESCRIPTION), `[Full release notes](${url})`),
  });
}
if (chinese) {
  embeds.push({
    title: `Ludonimbus ${version} 更新内容`,
    url: `${url}#${encodeURIComponent("中文")}`,
    color: COLOR,
    description: fit(chinese, Math.min(zhMax, MAX_DESCRIPTION), `[完整更新说明](${url})`),
  });
}

const message = {
  username: "Ludonimbus",
  avatar_url: AVATAR,
  content: `**Ludonimbus ${version} is out!** Update from the app, or [download it here](<${url}>).`,
  embeds,
  allowed_mentions: { parse: [] },
};

if (dryRun) {
  console.log(JSON.stringify(message, null, 2));
  process.exit(0);
}

const webhook = process.env.DISCORD_WEBHOOK_URL;
if (!webhook) throw new Error("DISCORD_WEBHOOK_URL is not set");
const res = await fetch(`${webhook}?wait=true`, {
  method: "POST",
  headers: { "Content-Type": "application/json" },
  body: JSON.stringify(message),
});
if (!res.ok) {
  // The webhook URL is a secret: report Discord's answer, never the URL.
  console.error(`Discord answered ${res.status}: ${(await res.text()).slice(0, 500)}`);
  process.exit(1);
}
console.log(`Posted the ${version} notes to Discord.`);
