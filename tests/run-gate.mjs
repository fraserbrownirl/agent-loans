#!/usr/bin/env node
/**
 * The anchor test gate. Runs ts-mocha exactly as `npm run test:ts` always
 * has, with --forbid-pending / --forbid-only so a skip or .only turns the
 * gate red instead of passing silently — "executed" means ran and passed;
 * pending is not executed (audit R3: describe.skip around two failing
 * tests left the suite green at "69/69").
 *
 * The count check is mechanical and derives BOTH sides from mocha's own
 * registry, never from a regex over source (a regex miscounts it.skip /
 * xit, loop-generated tests and block comments, and a gate that goes red
 * on good tests gets edited instead of the test). tests/gate-reporter.cjs
 * walks the suite tree at end-of-run — which includes tests registered
 * late, e.g. an it() nested inside another it() that mocha then never
 * executes — and prints a gate:registry marker compared here against the
 * executed count.
 *
 * Exit code: mocha's own when non-zero; 1 when the registry marker is
 * missing, no tests were registered, or the counts disagree.
 */
import { spawnSync } from "node:child_process";

const args = [
  "-p", "./tsconfig.json",
  "-t", "1000000",
  "--forbid-pending",
  "--forbid-only",
  "--reporter", "tests/gate-reporter.cjs",
  "tests/test_*.ts",
  "tests/test_v2/*.ts",
  "tests/test_root_escrow/*.ts",
];
const run = spawnSync("npx", ["ts-mocha", ...args], {
  stdio: ["inherit", "pipe", "inherit"],
  env: process.env,
  encoding: "utf8",
  maxBuffer: 16 * 1024 * 1024,
});
process.stdout.write(run.stdout ?? "");

if (run.error) {
  console.error("gate: failed to spawn ts-mocha:", run.error.message);
  process.exit(1);
}
if (run.status !== 0) {
  process.exit(run.status ?? 1);
}

const marker = run.stdout.match(/^gate:registry (\{.+\})$/m);
if (!marker) {
  console.error("gate: registry marker missing — the gate reporter did not run");
  process.exit(1);
}
const registry = JSON.parse(marker[1]);
const executed = registry.passes + registry.failures + registry.pending;

if (registry.registered === 0) {
  console.error("gate: mocha registered ZERO tests — discovery is broken");
  process.exit(1);
}
if (registry.registered !== executed) {
  console.error(
    `\ngate: TEST COUNT MISMATCH — ${registry.registered} tests registered in ` +
      `mocha's suite tree, but only ${executed} executed. A test is registered ` +
      `but never runs (commonly an it() nested inside another it()).`
  );
  process.exit(1);
}
console.log(`\ngate: ${executed}/${registry.registered} registered tests executed`);
