# gritlint check: speed report

Workload: `gritlint check --format json .` on a large TypeScript monorepo used as
the read-only corpus (8,299 files, 40 rules, 17,664 rule x file evaluations, 0
findings, 4,218-byte JSON report). Branch: `optimize/gritlint-speed`.

## Overall result

| Metric | Baseline | Final | Change | Target |
|---|---|---|---|---|
| CPU seconds (median of 3, paired) | 301.1 | 227.0 | -24.6% | - |
| Wall seconds (same pairs) | not comparable this window | not comparable this window | host load pushed the baseline to 218 s | 10 s, not demonstrated |
| JSON output | sha `0711a3f1` | sha `0711a3f1` | byte-identical | required |

Both binaries ran back-to-back in one window on the same corpus with
byte-identical JSON. CPU does not depend on how loaded the host is; wall time
does, and the window measured here was loaded enough that its wall figures say
nothing. The earlier window, measured before change 6, read 42.46 s -> 8.44 s
and 299.3 s -> 37.8 s of CPU; change 6 trades most of that CPU saving for the
refusal invariant, because a file the path filter rejects is now parsed again
for its refusal. Held out on this
repository's own tree (201 files, 29 rules), the same pairing: wall 10.39 s ->
0.43 s and CPU 6.33 s -> 0.40 s, output sha `ee9e5e18` identical on both sides.

No regressions: both workloads exit 0 with identical JSON, and the derivation's
unit tests and the scan contract suite
plus the scan, engine, fixture, export, LSP and loading contract suites,
`clippy --all-targets` and `rustfmt --check` are clean at the final commit.

## What the check was spending time on

Two structural facts shaped every change:

- A single-file rule's step receives the rule's whole language batch, and the
  engine parses each file inside the rule's own execution. Nothing prunes by
  path or content before that.
- A multifile rule's step is one batch per directory, and the batch only matches
  if every part finds a file in it, so a directory missing a required part can
  never match.

## Changes

Each was measured against the state before it, so the percentages are
incremental contributions, not the overall gain.

### 1. `$filename` prefilter for single-file rules (`324ab5e`)

Derive the path-regex branches a rule requires of `$filename` (including through
pattern-definition calls) at rule load, and skip single-file execution for paths
that no branch can match. The plan is untouched, so reports stay byte-identical.

- Forecast: the largest single-file rule loaded 5,543 files where only 1,687
  could match its path regex.
- Result: CPU 300 s -> 179 s (-40%), wall -18% in the same window. The estimate
  held.

### 2. Directory skip for multifile rules (`f775926`)

Derive each multifile part's required name regexes and skip a directory batch
when some part can match no file in it, parsing only the candidates a part could
load so a malformed target still refuses the run.

- Forecast: 1,214 directories hold tsconfig files but only 90-147 hold each role
  file.
- Result: CPU 178 s -> 120 s (-33%), wall -49% in the same window. The estimate
  held.

### 3. Required-literal prefilter for single-file rules (`460118b`)

Derive the literal text a rule's `where` clause requires — or-branches
intersect, pattern definitions inline, snippet metavariables count as file text,
raw-string escapes are honoured — and drop files whose text lacks it before the
engine loads them. Anything the derivation does not recognize bails to no
filter. Parse refusals for skipped files are still produced.

- Forecast: the worker rule's pattern requires the module literal it imports,
  yet its step loaded 5,543 JS files of which only 7 contain it.
- Result: CPU 120 s -> 52 s (-56%), wall -54% in the same window. The estimate
  held.

### 4. Alternative-literal prefilter for `or` rules (`2f216d2`)

A rule written `or { \`a\`, \`b\` } as $x where { ... }` needs at least one
alternative's literal in a file. Derive that alternative set (snippets become
their literal runs, pattern definitions inline, conjunctions union, or-branches
keep a guarantee only when every branch has one) and skip files containing none
of them. Targets rules that run over every JSON file.

- Measured on its own: CPU 52.5 s -> 37.7 s (-28%), but wall 7.44 s -> 6.71 s
  (-9.8%), inside the run's 15% keep threshold, so it was ruled inconclusive and
  preserved on a side branch rather than merged there.
- It is included in this branch on the operator's instruction to proceed after
  the target was met. Because it was integrated rather than kept on its own
  merits, its incremental contribution inside the final number is not separately
  attributable; the confirmation pairing above is the reportable result.

### 5. Escape accuracy in the literal derivation (`568aeda`)

A regex escape stands for something other than its own letters (`\x41` is `A`),
so a pattern containing a non-punctuation escape now derives no literal and its
rule keeps filtering nothing. Without this, a file that matched only through an
escaped code point was skipped and its finding lost. The lesson is recorded as
`docs/solutions/logic-errors/regex-escape-payload-is-not-required-text.md`.

### 6. Refusals for files the filters reject (`<this change>`)

A file the derivation decides cannot match was skipped before the engine
parsed it, so a malformed file that no remaining rule read stopped refusing the
run. Every skipped file is now parsed for its refusal, which costs the parse the
filter used to avoid: CPU over the pre-derivation binary falls from about 87% to
24.6% on the measured corpus. The remaining lever is one parse pass per
language shared across every rule of that language, which is the next experiment
and not part of this change.

## Evidence quality

- Gains are bounded by a 15% relative threshold at a 0.5 noise threshold on
  medians of 3-10 alternating pairs. The host is shared, so individual wall
  samples swing by several times; CPU-seconds is the load-independent signal and
  moves with wall in every window.
- Correctness rests on three layers: the byte-identical output gate on both
  corpora; a positive-control corpus containing real violations of two rules
  (both binaries report the same findings); and a malformed target that still
  refuses the run when its content lacks the filter literal.
- The derivation is deliberately one-sided: unrecognized shapes yield no filter.
  A regex alternation still yields no literal, so it costs opportunity, not
  correctness.
- A rule's `$filename` or the `$name` argument of `file($name, $body)` is a path,
  not file text; only the body may feed a literal assertion, which the
  derivation enforces.

## Remaining opportunity

- Parse sharing across rules. The engine's problem type holds one pattern and
  parses a file inside each execution, so N rules over one batch cost N parses.
  Fixing it needs a multi-pattern problem or a parse cache upstream.
- Multifile `where` clauses rarely yield a usable literal: in the bundled packs
  most conjuncts are negated or the snippets are shorter than the 6-byte floor.
  A version of this change measured 12% CPU on its own and was reverted.
- These are opportunities, not fresh forecasts; the profile behind them is from
  the state after change 3.
