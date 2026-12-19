#!/usr/bin/env bun
import { readFileSync } from "node:fs";
import { spawnSync } from "node:child_process";

const args = process.argv.slice(2);
const dryRun = args.includes("--dry-run");
const noPush = args.includes("--no-push");
const suggestFlag = args.includes("--suggest");
const targetArg = args.find((a) => !a.startsWith("-"))?.trim() ?? "";

function run(cmd: string, cmdArgs: string[], capture = false): string {
  const res = spawnSync(cmd, cmdArgs, {
    stdio: capture ? ["ignore", "pipe", "pipe"] : "inherit",
    encoding: "utf8",
  });
  if (res.status !== 0) {
    if (capture && res.stderr) console.error(res.stderr.trim());
    process.exit(res.status ?? 1);
  }
  return capture ? (res.stdout ?? "").trim() : "";
}

function tagExists(tag: string): boolean {
  const res = spawnSync("git", ["rev-parse", "-q", "--verify", `refs/tags/${tag}`], {
    stdio: "ignore",
  });
  return res.status === 0;
}

function readCurrentVersion(): string {
  const pkg = JSON.parse(readFileSync("package.json", "utf8")) as { version?: string };
  if (!pkg.version) throw new Error("Missing version in package.json");
  return pkg.version;
}

function bumpSemver(current: string, kind: string): string {
  const clean = current.split("-")[0];
  const parts = clean.split(".").map(Number);
  if (parts.length !== 3 || parts.some(Number.isNaN)) {
    throw new Error(`Current version '${current}' is not a valid x.y.z semver`);
  }
  const [maj, min, pat] = parts;
  if (kind === "major") return `${maj + 1}.0.0`;
  if (kind === "minor") return `${maj}.${min + 1}.0`;
  if (kind === "patch") return `${maj}.${min}.${pat + 1}`;
  const explicit = kind.replace(/^v/, "");
  if (!/^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/.test(explicit)) {
    console.error(
      "Usage: bun run release <patch|minor|major|x.y.z> [--dry-run] [--no-push]\n" +
        "       bun run release --suggest",
    );
    process.exit(1);
  }
  return explicit;
}

const currentVersion = readCurrentVersion();

if (suggestFlag || !targetArg) {
  const lastTagRes = spawnSync("git", ["describe", "--tags", "--abbrev=0"], { encoding: "utf8" });
  const range = lastTagRes.status === 0 && lastTagRes.stdout.trim()
    ? `${lastTagRes.stdout.trim()}..HEAD`
    : "HEAD";
  const subjects = run("git", ["log", range, "--pretty=%s"], true)
    .split(/\r?\n/)
    .filter(Boolean);
  const hasFeat = subjects.some((s) => /^feat(\(.+\))?(!)?:/i.test(s));
  const recommended = hasFeat ? "minor" : "patch";
  const suggestedVersion = bumpSemver(currentVersion, recommended);
  console.log(`Current: v${currentVersion} (${subjects.length} commit(s) since ${range})`);
  console.log(`Suggested bump: ${recommended} -> v${suggestedVersion}`);
  if (!targetArg) process.exit(0);
}

const nextVersion = bumpSemver(currentVersion, targetArg);
if (nextVersion === currentVersion) {
  console.error(`Target version v${nextVersion} is already the current version.`);
  process.exit(1);
}

const tag = `v${nextVersion}`;
if (tagExists(tag)) {
  console.error(`Tag ${tag} already exists.`);
  process.exit(1);
}

const branch = run("git", ["branch", "--show-current"], true);
if (branch !== "main") {
  console.error(`Releases must run from 'main' (currently on '${branch || "detached"}').`);
  process.exit(1);
}

const status = run("git", ["status", "--porcelain"], true);
if (status.length > 0) {
  console.error("Working tree is not clean. Commit or stash changes before releasing.");
  process.exit(1);
}

if (!dryRun && !noPush) {
  run("git", ["fetch", "origin", "main", "--tags"]);
  const behind = Number(run("git", ["rev-list", "--count", "HEAD..origin/main"], true));
  if (behind > 0) {
    console.error(`Local main is ${behind} commit(s) behind origin/main. Pull or rebase first.`);
    process.exit(1);
  }
}

if (dryRun) {
  console.log(`[dry-run] Current: v${currentVersion} -> Next: ${tag}`);
  console.log(`[dry-run] Would run local quality gate (tsc, bun test, build, cargo test --locked, clippy).`);
  console.log(`[dry-run] Would bump manifests + lockfiles, commit "Release ${tag}", tag ${tag}.`);
  console.log(
    noPush
      ? `[dry-run] Would skip push (--no-push).`
      : `[dry-run] Would run: git push origin main --follow-tags`,
  );
  process.exit(0);
}

console.log(`\n==> Running local quality gate for ${tag}...`);
run("bun", ["x", "tsc", "--noEmit"]);
run("bun", ["test"]);
run("bun", ["run", "build"]);
run("cargo", ["test", "--locked", "--manifest-path", "src-tauri/Cargo.toml"]);
run("cargo", ["clippy", "--locked", "--manifest-path", "src-tauri/Cargo.toml", "--all-targets", "--", "-D", "warnings"]);

console.log(`\n==> Bumping manifests and verifying lockfiles for ${tag}...`);
run("bun", ["scripts/bump.ts", nextVersion]);
run("cargo", ["check", "--locked", "--manifest-path", "src-tauri/Cargo.toml"]);

console.log(`\n==> Committing and tagging ${tag}...`);
run("git", [
  "add",
  "package.json",
  "bun.lock",
  "src-tauri/tauri.conf.json",
  "src-tauri/Cargo.toml",
  "src-tauri/Cargo.lock",
]);
run("git", ["commit", "-m", `Release ${tag}`]);
run("git", ["tag", "-a", tag, "-m", `Release ${tag}`]);

if (noPush) {
  console.log(`\nPrepared Release ${tag} locally. Run:\n  git push origin main --follow-tags`);
} else {
  console.log(`\n==> Pushing main and ${tag} to origin...`);
  run("git", ["push", "origin", "main", "--follow-tags"]);
}
