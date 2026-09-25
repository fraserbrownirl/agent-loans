#!/usr/bin/env node
/**
 * The anchor test gate. Runs ts-mocha exactly as `npm run test:ts` always
 * has, then performs the count check mechanically: the number of `it(...)`
 * blocks declared in the test files must equal the number mocha reports
 * executing. A test that is declared but never runs (e.g. an `it()` nested
 * inside another `it()` — mocha registers it after the run list is fixed)
 * leaves every gate green while coverage silently shrinks.
 *
 * Exit code: mocha's own when non-zero; 1 when the counts disagree.
 */
import { spawnSync } from "node:child_process";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";

const GLOBS = ["tests", "tests/test_v2", "tests/test_root_escrow"];

function declaredCount() {
  let n = 0;
  for (const dir of GLOBS) {
    for (const file of readdirSync(dir)) {
      if (!/^test_.*\.ts$/.test(file)) continue;
      const src = readFileSync(join(dir, file), "utf8");
      const matches = src.match(/^\s*it\(\s*["'`]/gm);
      n += matches ? matches.length : 0;
    }
  }
  return n;
}

const args = [
  "-p", "./tsconfig.json",
  "-t", "1000000",
  "tests/test_*.ts",
  "tests/test_v2/*.ts",
  "tests/test_root_escrow/*.ts",
];
const run = spawnSync("npx", ["ts-mocha", ...args], {
  stdio: ["inherit", "pipe", "inherit"],
  env: process.env,
  encoding: "utf8",
});
process.stdout.write(run.stdout ?? "");

if (run.error) {
  console.error("gate: failed to spawn ts-mocha:", run.error.message);
  process.exit(1);
}
if (run.status !== 0) {
  process.exit(run.status ?? 1);
}

const passing = Number(run.stdout.match(/(\d+) passing/)?.[1] ?? -1);
const pending = Number(run.stdout.match(/(\d+) pending/)?.[1] ?? 0);
const declared = declaredCount();
const executed = passing + pending;

if (declared !== executed) {
  console.error(
    `\ngate: TEST COUNT MISMATCH — ${declared} it() blocks declared in test files, ` +
      `but mocha executed ${executed}. A test is declared but never runs ` +
      `(commonly an it() nested inside another it()).`
  );
  process.exit(1);
}
console.log(`\ngate: ${executed}/${declared} declared tests executed`);
