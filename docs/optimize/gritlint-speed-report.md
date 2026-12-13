# gritlint check: speed report

Workload: `gritlint check --format json .` on the large TypeScript monorepo (8,299 files,
40 rules, 17,664 rule x file evaluations, 0 findings, 4,218-byte JSON report).
Branch: `optimize/gritlint-speed`, final commit `465488a`.

## Overall result

| Metric | Original baseline (`f18e55c`) | Final (`465488a`) | Change | Target |
|---|---|---|---|---|
| Wall seconds (median, paired) | 37.63 s | 7.90 s | -79.0% | 10 s, met |
| CPU seconds | 296.6 | 52.0 | -82.4% | - |
| JSON output | sha `0711a3f1` | sha `0711a3f1` | byte-identical | required |

The Phase 1 baseline of 21.5 s was taken under lighter host load. The numbers
above are one paired window (both binaries alternating, 3 pairs each) and are
the reportable ones: they compare the original revision against the final state
directly, so they do not depend on how loaded the host was at either end.

Held out, on this repository's own tree (201 files, 29 rules), the same pairing:

| | Baseline | Final | Change |
|---|---|---|---|
| Wall seconds (median of 2) | 3.20 s | 0.65 s | -80% |
| CPU seconds | 6.54 | 1.88 | -71% |

Output sha `eda3c30b` identical on both sides. No regressions to record: both
workloads exit 0 with identical JSON, and the 148 `gritlint_core` tests,
`clippy --all-targets` and `rustfmt --check` are clean at the final commit.

## Changes, forecast against result

Each change was measured against the state that preceded it, not against the
original baseline, so the percentages below are incremental contributions.

### 1. `$filename` prefilter for single-file rules (`adc8902`)

- Forecast: the biggest single-file rule (the worker rule) loaded 5,543 files
  when only 1,687 could match its path regex; expected upper bound ~70 CPU-s of
  a 280 CPU-s remainder.
- Result: CPU 295 s -> 180 s (-39%) in a paired window, wall -18%. Evidence
  supports the estimate.
- Mechanism: a single-file rule's `$filename <: <regex>` conjuncts (directly or
  through a pattern definition) become a path filter applied when the step
  files are chosen. Unrecognized shapes bail to no filter.

### 2. Directory skip for multifile rules (`e4768a2`)

- Forecast: 1,214 directories hold tsconfig files but only 90-147 hold each
  role file, and a multifile step is conjunctive, so a directory missing a
  required part can never match. Expected upper bound ~64 CPU-s.
- Result: CPU 180 s -> 120 s (-33%). Evidence supports the estimate.
- Mechanism: each multifile part's required name regex is derived; a directory
  batch whose files cannot supply one of the parts is skipped.

### 3. Required-literal prefilter for single-file rules (`465488a`)

- Forecast: the worker rule's pattern requires the module literal
  `cloudflare:workers`, yet its step loaded 5,543 JS files; only 7 contain it.
  Expected upper bound ~70 CPU-s.
- Result: CPU 120 s -> 52 s (-56%), wall -54% in the same paired window as the
  change. Evidence supports the estimate.
- Mechanism: the literal a rule's `where` clause requires is derived from the
  body (or-branches intersect, pattern definitions inline, snippet metavariables
  are file text, raw-string escapes honoured) and files lacking it are dropped
  before the engine loads them. Parse refusals for skipped files are still
  produced, so a malformed target refuses exactly as before.
- Bounded by: conservative bail-to-no-filter on any shape the derivation does
  not recognize, a positive-control corpus holding two real worker violations
  (reports byte-identical findings on both binaries), and the byte-identical
  output gate.

### Not kept: alternative prefilter for `or` rules (`7a861a3`, branch `optimize/gritlint-speed-cpu`)

- Forecast: the ts-extensions pack rule runs over every JSON file and costs
  17.6 CPU-s on its own; a file needs at least one of the rule's alternative
  literals. Expected upper bound ~17 CPU-s.
- Result: CPU 52.5 s -> 37.7 s (-28%), holdout wall 3.14 s -> 1.20 s (-62%),
  but wall on the main workload moved only 7.44 s -> 6.71 s (-9.8%), inside this
  run's 15% keep threshold. `decide.mjs`: inconclusive.
- Disposition: preserved on its own branch rather than committed here, because
  the approved keep rule is stated on wall seconds. Output is identical and the
  positive control (a tsconfig with `allowImportingTsExtensions` inside
  `compilerOptions` still reports; outside it, does not) passes.

## Evidence quality

- Gains are bounded by the 15% relative threshold at a 0.5 noise threshold, on
  medians of 3-10 alternating pairs. The host is shared, so wall samples swing
  by 2-3x; CPU-seconds is the load-independent signal and moves with wall in
  every window.
- Confirmation is the original-baseline-versus-final pairing above, on both the
  weighted workload and the holdout.
- The harness does not check: whether a rule's derived literal is complete
  (only that it is sound); the derivation under-bails in one known direction
  (a regex alternation yields no literal). Both cost opportunity, not
  correctness.
- No unverified constraint was found: the derived filters were proven on the
  positive-control corpus, where both binaries report the same findings, and on
  two corpora where the output is byte-identical.

## Remaining opportunity

- Parse sharing across rules. `marzano_core::problem::Problem` holds one pattern,
  and `execute_files` parses the file inside that call, so N rules over one
  batch cost N parses. Fixing it needs a multi-pattern problem or a parse cache
  in the upstream engine (biomejs/gritql) and was out of scope here.
- The same literal technique applied to multifile `where` clauses would remove
  part of the remaining pack CPU (~35 CPU-s of the final 52).
- Both are opportunities, not measured forecasts: the profile behind them is
  from the state after change 3.

## Run accounting

- Stopping reason: the declared target (wall 10 s) is met with byte-identical
  output.
- Duration: about 2h45m of the 3h active budget, 3 kept experiments, 1 measured
  and preserved candidate, 1 deferred hypothesis (it became change 3).
- Judge cost: none (no model judge in this spec). Run cost: 0 recorded; worker
  spend is not metered on this host.
- Ledger: `experiment-log.yaml` and `spec.yaml` under this run's state root.
