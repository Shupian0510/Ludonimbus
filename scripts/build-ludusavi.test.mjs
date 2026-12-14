// When a kept Ludusavi may go into a package, and what a new one is built
// from. Cargo, the compilers and crates.io are stand-ins: nothing is compiled
// or downloaded.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";

const options = { skip: process.platform === "win32" && "the script is for Linux" };
const pins = readFileSync("scripts/prepare-sidecars.sh", "utf8");
const pinned = (name) => pins.match(new RegExp(`^${name}=(.+)$`, "m"))[1];
const version = pinned("LUDUSAVI_VERSION");
const crate = pinned("LUDUSAVI_SHA256_CRATE");

// What each program prints. Cargo also writes down the environment it got and
// makes a "Ludusavi" that knows its version.
const programs = {
  rustc: "rustc 1.100.1\nhost: aarch64-unknown-linux-gnu",
  cc: "cc 11.4.0\nmore",
  ldd: "ldd 2.35\nmore",
  curl: `{"name":"ludusavi","vers":"0.0.1","cksum":"00"}\n{"name":"ludusavi","vers":"${version}","deps":[],"cksum":"${crate}"}`,
};
const cargo = `#!/bin/sh
if [ "$1" = -V ]; then echo "cargo 1.100.1"; exit; fi
env > "$(dirname "$0")/built"
while [ $# -gt 0 ]; do
  case "$1" in --version) version="$2" ;; --root) root="$2" ;; esac
  shift
done
mkdir -p "$root/bin"
printf '#!/bin/sh\\necho ludusavi %s\\n' "$version" > "$root/bin/ludusavi"
chmod +x "$root/bin/ludusavi"
`;

function machine(t) {
  const root = mkdtempSync(join(tmpdir(), "ludonimbus-ludusavi-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  for (const dir of ["bin", "scripts"]) mkdirSync(join(root, dir));
  for (const name of ["build-ludusavi.sh", "prepare-sidecars.sh"]) copyFileSync(join("scripts", name), join(root, "scripts", name));
  const program = (name, script) => writeFileSync(join(root, "bin", name), script, { mode: 0o755 });
  const says = (name, text) => program(name, `#!/bin/sh\ncat <<'EOF'\n${text}\nEOF\n`);
  for (const [name, text] of Object.entries(programs)) says(name, text);
  program("cargo", cargo);
  const kept = join(root, "kept");
  const run = (args, env = {}) => {
    const path = `${join(root, "bin")}:${process.env.PATH}`;
    const { status, stdout, stderr } = spawnSync("bash", [join(root, "scripts/build-ludusavi.sh"), ...args], {
      env: { PATH: path, HOME: root, ...env },
      encoding: "utf8",
    });
    return { ok: status === 0, said: stdout + stderr };
  };
  return {
    kept,
    says,
    pin: (from, to) => writeFileSync(join(root, "scripts/prepare-sidecars.sh"), pins.replace(from, to)),
    key: () => run(["--key"]).said.trim(),
    usable: () => run(["--check", kept]).ok,
    build: (env) => run([kept], env),
    // What Cargo saw of the environment, if it was asked to build.
    built: () => existsSync(join(root, "bin/built")) && readFileSync(join(root, "bin/built"), "utf8"),
  };
}

test("a kept build is used again as long as nothing changed", options, (t) => {
  const { key, usable, build } = machine(t);
  const first = key();
  assert.match(first, new RegExp(`^ludusavi-${version}-aarch64-unknown-linux-gnu-[0-9a-f]{16}$`));
  assert.equal(usable(), false, "nothing is kept yet");
  assert.ok(build().ok);
  assert.ok(usable());
  assert.equal(key(), first);
});

test("a damaged one is not used, and a new build takes its place", options, (t) => {
  const { kept, usable, build } = machine(t);
  const program = join(kept, "ludusavi");
  const madeFrom = join(kept, "made-from.txt");
  const damage = {
    "other content": () => writeFileSync(program, readFileSync(program, "utf8") + "\n"),
    "cut off": () => writeFileSync(program, ""),
    "no program": () => rmSync(program),
    "no list of what it was made from": () => rmSync(madeFrom),
    "half of that list": () => writeFileSync(madeFrom, readFileSync(madeFrom, "utf8").slice(0, 40)),
  };
  for (const [what, spoil] of Object.entries(damage)) {
    assert.ok(build().ok);
    spoil();
    assert.equal(usable(), false, what);
  }
  assert.ok(build().ok);
  assert.ok(usable());
});

test("one that is another version than it should be is not used", options, (t) => {
  const { kept, usable, build } = machine(t);
  assert.ok(build().ok);
  const program = join(kept, "ludusavi");
  const madeFrom = join(kept, "made-from.txt");
  const sum = () => spawnSync("sha256sum", [program], { encoding: "utf8" }).stdout.split(" ")[0];
  const before = sum();
  writeFileSync(program, "#!/bin/sh\necho ludusavi 0.0.1\n");
  writeFileSync(madeFrom, readFileSync(madeFrom, "utf8").replace(before, sum()));
  assert.equal(usable(), false);
});

test("another version, source, compiler or system library needs a build of its own", options, (t) => {
  const changes = {
    version: (m) => m.pin(`LUDUSAVI_VERSION=${version}`, "LUDUSAVI_VERSION=9.9.9"),
    source: (m) => m.pin(crate, "0".repeat(64)),
    rustc: (m) => m.says("rustc", programs.rustc.replace("1.100.1", "1.101.0")),
    architecture: (m) => m.says("rustc", programs.rustc.replace("aarch64", "x86_64")),
    "C compiler": (m) => m.says("cc", "cc 12"),
    "C library": (m) => m.says("ldd", "ldd 2.39"),
  };
  for (const [what, change] of Object.entries(changes)) {
    const m = machine(t);
    const before = m.key();
    assert.ok(m.build().ok);
    change(m);
    assert.notEqual(m.key(), before, what);
    assert.equal(m.usable(), false, what);
  }
});

test("only the pinned source is built", options, (t) => {
  for (const listed of [programs.curl.replace(crate, "f".repeat(64)), '{"name":"ludusavi","vers":"0.0.1","cksum":"00"}']) {
    const { says, usable, build, built } = machine(t);
    says("curl", listed);
    const { ok, said } = build();
    assert.equal(ok, false);
    assert.match(said, new RegExp(`pins ${crate}`));
    assert.equal(built(), false, "Cargo is not asked");
    assert.equal(usable(), false);
  }
});

test("variables that would change the program don't reach the build", options, (t) => {
  const { build, built, key } = machine(t);
  const before = key();
  assert.ok(build({ RUSTFLAGS: "-Copt-level=0", CFLAGS: "-O0", LUDUSAVI_VERSION: "0.0.1", CARGO_HOME: "/cargo" }).ok);
  assert.doesNotMatch(built(), /RUSTFLAGS|CFLAGS|LUDUSAVI_/);
  assert.match(built(), /^CARGO_HOME=\/cargo$/m);
  assert.equal(key(), before);
});
