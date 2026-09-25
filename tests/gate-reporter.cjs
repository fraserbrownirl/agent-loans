/**
 * Spec reporter + registry dump for the count gate (audit R3). At
 * end-of-run it walks mocha's suite tree — the runner's own registry,
 * which includes tests registered LATE during execution: an it() nested
 * inside another it() registers when the outer test runs, after the run
 * list is fixed, and never executes. A source regex cannot count tests
 * correctly (it.skip/xit, loop-generated tests, block comments); the
 * suite tree can. The marker line is consumed by tests/run-gate.mjs.
 */
const { reporters } = require("mocha");

class GateReporter extends reporters.Spec {
  constructor(runner) {
    super(runner);
    runner.on("end", () => {
      let registered = 0;
      const walk = (suite) => {
        registered += suite.tests.length;
        for (const child of suite.suites) walk(child);
      };
      walk(runner.suite);
      const stats = runner.stats || {};
      console.log(
        "gate:registry " +
          JSON.stringify({
            registered,
            passes: stats.passes ?? 0,
            failures: stats.failures ?? 0,
            pending: stats.pending ?? 0,
          })
      );
    });
  }
}

module.exports = GateReporter;
