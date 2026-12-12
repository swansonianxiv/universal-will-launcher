#!/usr/bin/env bun
import { readFileSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";

const raw = process.argv[2]?.trim() ?? "";
const version = raw.replace(/^v/, "");
if (!/^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/.test(version)) {
  console.error("Usage: bun run bump <semver>  (e.g. bun run bump 0.1.5)");
  process.exit(1);
}

function replaceVersion(path: string, pattern: RegExp, replacement: string) {
  const before = readFileSync(path, "utf8");
  if (!pattern.test(before)) {
    throw new Error(`Could not find version field in ${path}`);
  }
  const after = before.replace(pattern, replacement);
  if (after !== before) writeFileSync(path, after);
}

function run(cmd: string, args: string[]) {
  const res = spawnSync(cmd, args, { stdio: "inherit" });
  if (res.status !== 0) process.exit(res.status ?? 1);
}

replaceVersion("package.json", /("version"\s*:\s*)"[^"]+"/, `$1"${version}"`);
replaceVersion("src-tauri/tauri.conf.json", /("version"\s*:\s*)"[^"]+"/, `$1"${version}"`);
replaceVersion(
  "src-tauri/Cargo.toml",
  /(\[package\][\s\S]*?\nversion\s*=\s*)"[^"]+"/,
  `$1"${version}"`,
);

// Keep Cargo.lock and bun.lock in sync so CI `--locked` / `--frozen-lockfile` never drift.
run("cargo", ["update", "--workspace", "--offline", "--manifest-path", "src-tauri/Cargo.toml"]);
run("bun", ["install"]);
run("bun", ["install", "--frozen-lockfile"]);

console.log(`\nBumped Universal Will Launcher to v${version} and verified both lockfiles.`);
