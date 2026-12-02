#!/usr/bin/env node
// Posts a published release's notes to Discord: the English notes to
// #updates, the Chinese notes to #更新 (release.yml, job `discord`;
// docs/release-process.md). Members see the channel of the language they
// picked in the server's onboarding.
//
//   gh release view v1.1.0 --json name,tagName,body,url > release.json
//   DISCORD_WEBHOOK_URL=... DISCORD_WEBHOOK_URL_ZH=... node scripts/discord-release.mjs release.json
//   node scripts/discord-release.mjs release.json --dry-run    prints both messages instead
//
// The release body is CHANGELOG.md's section for the version (### 中文 and
// ### English, see release.yml), then after a "---" the download table and
// the code-signing link, which are dropped here. Each language becomes one
// wide message with Discord formatting (a heading, bold lead-ins), ending with
// each platform's download link and the install guide
// (release-downloads.mjs), cut at a line break with a link to the full notes
// when it would pass Discord's 2000 characters. A language whose webhook isn't
// set is skipped.
import { readFileSync } from "node:fs";
import { downloads, guide } from "./release-downloads.mjs";

const LIMIT = 1990; // Discord allows 2000 characters in one message; a little room for how it counts emoji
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

/** The notes without what release.yml appends after "---" (downloads, code signing policy). */
function notes(body) {
  const text = String(body ?? "").replace(/\r\n/g, "\n");
  const cut = text.indexOf("\n---\n");
  return cut >= 0 ? text.slice(0, cut) : text;
}

/** owner/name, from the release's page. */
const repo = new URL(url).pathname.split("/").slice(1, 3).join("/");
/** Each platform's download, one line of links. */
const links = downloads(repo, version)
  .filter((d) => d.short !== "Decky")
  .map((d) => `[${d.short}](<${d.url}>)`)
  .join(" · ");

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

// UTF-16 units: an emoji counts as two, the stricter way to count.
const length = (s) => s.length;

/**
 * Discord formatting for the changelog's plain text: "- Lead: rest" gets a
 * bold lead, and a short line on its own (like "What's new:" or "升级说明")
 * becomes bold. Text that already has formatting is left alone.
 */
function format(text) {
  return text
    .split("\n")
    .map((line) => {
      if (line.includes("**")) return line;
      // A ":" counts only before a space (not in "https://"); a "：" always does.
      const item = line.match(/^(\s*[-*]\s+)([^:：]{1,40}?)(：|:(?=\s|$))(.*)$/);
      if (item) return `${item[1]}**${item[2]}${item[3]}**${item[4]}`;
      const short = line.trim();
      const isList = /^([-*#>]|\d+[.)]\s)/.test(short);
      if (short && length(short) <= 40 && !isList && !/[.。!！?？]$/.test(short)) return `**${short}**`;
      return line;
    })
    .join("\n");
}

/** `body` cut at a line break so that head + body + tail fit in one message. */
function fit(head, body, tail, more) {
  const room = LIMIT - length(head) - length(tail);
  if (length(body) <= room) return head + body + tail;
  const chars = Array.from(body).slice(0, room - length(more) - 3).join("");
  const nl = chars.lastIndexOf("\n");
  const cut = nl > chars.length / 2 ? chars.slice(0, nl) : chars;
  return `${head}${cut.trimEnd()}\n…\n${more}${tail}`;
}

const parts = sections(notes(release.body));
const languages = [
  {
    name: "English",
    webhookEnv: "DISCORD_WEBHOOK_URL",
    text: parts.English ?? "",
    head: `# ☁️ Ludonimbus ${version} is out\n`,
    tail: `\n\n📥 Download: ${links}\n📖 [How to install](<${guide("en")}>) · or update from the app`,
    more: `[Full release notes](<${url}>)`,
  },
  {
    name: "中文",
    webhookEnv: "DISCORD_WEBHOOK_URL_ZH",
    text: parts["中文"] ?? "",
    head: `# ☁️ Ludonimbus ${version} 发布了\n`,
    tail: `\n\n📥 下载：${links}\n📖 [安装说明](<${guide("zh")}>) · 也可以在应用里直接更新`,
    more: `[完整更新说明](<${url}>)`,
  },
];
if (languages.every((l) => !l.text)) throw new Error("the release body has neither ### English nor ### 中文");

const messages = languages
  .filter((l) => l.text)
  .map((l) => ({
    language: l.name,
    webhookEnv: l.webhookEnv,
    message: {
      username: "Ludonimbus",
      avatar_url: AVATAR,
      content: fit(l.head, format(l.text), l.tail, l.more),
      allowed_mentions: { parse: [] },
    },
  }));

if (dryRun) {
  for (const m of messages) {
    console.log(`----- ${m.language} → ${m.webhookEnv} (${length(m.message.content)} characters)`);
    console.log(m.message.content);
  }
  process.exit(0);
}

let posted = 0;
let failed = false;
for (const m of messages) {
  const webhook = process.env[m.webhookEnv];
  if (!webhook) {
    console.log(`${m.webhookEnv} is not set: skipping the ${m.language} notes.`);
    continue;
  }
  const res = await fetch(`${webhook}?wait=true`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(m.message),
  });
  if (res.ok) {
    posted++;
    console.log(`Posted the ${version} ${m.language} notes to Discord.`);
  } else {
    // The webhook URL is a secret: report Discord's answer, never the URL.
    console.error(`Discord answered ${res.status} for the ${m.language} notes: ${(await res.text()).slice(0, 500)}`);
    failed = true;
  }
}
if (failed || posted === 0) process.exit(1);
