// The rules as one file for installed programs (crates/core/src/rulepack.rs):
//
//   node scripts/rule-pack.mjs pack --version <seconds> --out pack.json
//   (tauri signer sign pack.json)
//   node scripts/rule-pack.mjs seal --pack pack.json --sig pack.json.sig --out rules.json
//
// The version is when the rules were last changed (the commit's time).
// .github/workflows/rules.yml runs it for what `main` holds.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");

function option(name) {
  const i = process.argv.indexOf(`--${name}`);
  const v = i < 0 ? undefined : process.argv[i + 1];
  if (!v) throw new Error(`--${name} is missing`);
  return v;
}

/** The rule files: path in the repository and text. */
function files() {
  const out = {};
  const take = (dir, ext) => {
    for (const f of fs.readdirSync(path.join(root, dir)).sort()) {
      const p = path.join(root, dir, f);
      if (f.endsWith(ext) && fs.statSync(p).isFile()) out[`${dir}/${f}`] = fs.readFileSync(p, "utf8").replaceAll("\r\n", "\n");
    }
  };
  take("adapters", ".yaml");
  take("adapters/achievements", ".json");
  take("rules/games", ".yaml");
  return out;
}

const [what] = process.argv.slice(2);
if (what === "pack") {
  const version = Number(option("version"));
  if (!Number.isInteger(version) || version < 1_700_000_000) throw new Error("--version: seconds since 1970");
  const list = files();
  fs.writeFileSync(option("out"), JSON.stringify({ version, files: list }));
  console.log(`rules of ${new Date(version * 1000).toISOString()}: ${Object.keys(list).length} files`);
} else if (what === "seal") {
  const sealed = { format: 1, pack: fs.readFileSync(option("pack"), "utf8"), signature: fs.readFileSync(option("sig"), "utf8").trim() };
  fs.writeFileSync(option("out"), JSON.stringify(sealed));
} else {
  throw new Error("pack or seal");
}
