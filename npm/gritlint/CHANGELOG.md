# @systemfsoftware/gritlint

## 0.8.0

### Minor Changes

- Add four composable packs: `package-scripts` keeps package scripts local; `vitest-scripts` splits Vitest unit and integration scripts; `test-types` keeps `test-types/` tsconfigs in the canonical two-file shape; and `application-tsconfig` refuses application tsconfig `paths` entries that point at declaration files. `vitest-scripts` and `application-tsconfig` require an `applications` parameter naming the repository's application folders.

- gritlint gains the `docs-layout` pack, with ten path rules that keep a repository's `docs/` tree to six folders: brainstorms, plans, solutions, ideation, explainers and pulse-reports.

## 0.7.1

### Patch Changes

- Releases are versioned by pnpm from this version on. The code is unchanged.

- `gritlint test` reads only the rule files, pack manifests, pack rules and
  fixture trees below the directory it tests. Files outside that layout, such as
  installed dependencies, build output or binaries, no longer cost memory or time
  and no longer fail the run, so `gritlint test` at a repository root finishes in
  milliseconds instead of growing with the repository.

## 0.7.0

### Patch Changes

- gritlint gains the `github-dir` pack, whose `github-dir-yaml-only` path rule reports every file under `.github/` that is not a `.yml` or `.yaml` file, except a legacy Markdown issue template under `.github/ISSUE_TEMPLATE/`.

  `gritlint check` derives what a rule requires before it runs and skips work that
  cannot match: a single-file rule's required `$filename` path pattern, the name
  patterns each multifile part needs in a directory, the literal a rule's `where`
  clause requires (including `or` alternatives), and only the body of
  `file($name, $body)` as file text. Reports stay byte-identical. On a large
  TypeScript monorepo the check's CPU falls about a quarter, and a file the
  filters skip is still parsed for its refusal, so a malformed target still
  refuses the run.

  A package can resolve to `dist/` for its workspace consumers by declaring `"gritlint": { "resolve": "dist" }` in its `package.json`. Three `source-resolution` rules check that its export map agrees:

  - `dist-resolve-no-source-condition`: a declared package carries the source condition on no `exports` subpath.
  - `tsdown-source-condition-required`: in a package with a bundler config and no declaration, every `exports` subpath that points at built output carries the condition.
  - `gritlint-resolve-value`: a `"gritlint"` key is exactly `{ "resolve": "dist" }`.

  `tsdown-exports` now accepts a bundler config that leaves `devExports` out; any `devExports` it sets must still be the condition string.

  `source-resolution/tsconfig-condition` reports the tsconfig file that fails it. A project with no `customConditions` key was reported against the alphabetically first tsconfig in its directory, which could be a sibling that passes. The finding now points at the failing project's `include`. A project whose `customConditions` lacks the condition is still reported at that list.

  **Breaking:** the `build-output-imports` pack is removed. A `gritlint.json` that still lists it fails to load; delete `"build-output-imports"` from `packs` when you upgrade.

  `ts-extensions` now reads only tsconfig files: its source-scanning `ts-extension-specifier` rule is removed. With `allowImportingTsExtensions` and `rewriteRelativeImportExtensions` off, `tsc` rejects a `.ts` specifier in an `import`, `export ... from` or `import()` of a file it checks (TS5097). It does not reject one in a type-position `import("./x.ts")` type, and it does not see a file outside every tsconfig project; nothing catches those now.

  On a 4,600-source monorepo a scan went from 274 to 22 CPU-seconds (14.6 s to 1.8 s wall).

  The `tsconfig-roles` pack adds `tsconfig-test-declarations`: a `tsconfig.test.json` must not set `composite`, `declaration` or `emitDeclarationOnly` to `true`, and must set all three to `false` itself when it `extends` a file outside its directory, which gritlint cannot read.

  With any of the three on, a test project computes a `.d.ts` for every module it compiles; `composite` does so even under `noEmit`. An exported test helper whose inferred type contains a large non-exported type makes the declaration printer inline it at every use site, and the compiler can exhaust memory before it reports TS4023 or TS7056. Nothing consumes a test project's declarations. A non-composite test project can stay in its solution's `references`, so `tsconfig-test-unreferenced` is unchanged.

## 0.6.1

### Patch Changes

- `tsconfig-dom-with-runtime-types` reports the config that combines `DOM` with runtime types. It reported the first tsconfig of the directory, which could be a clean sibling.

## 0.6.0

### Patch Changes

- `tsconfig-role-unreferenced` is split into `tsconfig-app-unreferenced`, `tsconfig-node-unreferenced` and `tsconfig-test-unreferenced`, and `tsconfig.build.json` is no longer judged.

  - A finding now points at the unreferenced role file. The single rule reported the first file of the directory that took part in the join, which was often a role file the solution does reference.
  - A build config is an emit-only, non-composite project, and `tsc -b` refuses to reference it (TS6306), so requiring a reference to it failed every package that follows that layout.

## 0.5.0

### Patch Changes

- An `import()` type now parses with a qualified member name (`import('react').JSX.Element`) and with an attributes object (`import('x', { with: { 'resolution-mode': 'import' } }).T`), and `ts-extension-specifier` and `dist-import-specifier` read only its module string, not a string in its attributes or type arguments.

  gritlint parses four TypeScript constructs it refused before, and `gritlint check` reports every file it cannot scan in one run.

  - A type parameter with a variance annotation (`<out T, in U, in out W>`), an `import('x').T` type, `export type * from 'x'` and `export type * as ns from 'x'` now parse. `import('x').T` is a new `import_type` node, which `ts-extension-specifier` and `dist-import-specifier` judge.
  - A JSX text or attribute string that holds an `&` which does not start an entity (`P&L`, `a&b`) parses in a `.tsx` file.
  - A run that meets several unparseable, oversized or unreadable files names each of them, one line per file in path order, instead of stopping at the first. One refused file still gives the same single error as before, and the language server drops the refused files one at a time as before.

## 0.4.0

### Patch Changes

- Path rules now judge hidden files, and a path rule no longer breaks a GritQL rule beside it.

  - The walk reaches dot-named files and folders (`.DS_Store`, `.hidden/`), so a path rule judges them. No GritQL rule reads them, as before.
  - A path rule's block was handed to every GritQL rule in the same scope as a library pattern, so a local path rule next to a local GritQL rule failed to compile. Path rules are no longer library patterns.

  gritlint gains path rules, which judge file paths and never read a file.

  - A rule whose fenced block is `path` takes `scope <regex>` (at most once) and `allow <regex>` lines. A path in scope that matches no `allow` pattern is one finding at that path. Patterns match the whole relative path, written with `/` separators.
  - `gritlint check` now walks every non-ignored file whatever its extension, so a `.txt` file or a file with no extension is judged by a path rule. A file no rule language parses is selected as unparsed, is never read, and reaches no GritQL rule.
  - A path rule takes no `locate` key and does not export to Biome (`export-path-only`).
  - The files-selected count in a report now includes every walked file.

  gritlint gains the `ts-extensions` pack, which fails TypeScript file extensions in module specifiers.

  - `tsconfig-ts-extensions` fails a `compilerOptions` that sets `allowImportingTsExtensions` or `rewriteRelativeImportExtensions` to `true`.
  - `ts-extension-specifier` fails a relative, absolute, `#` subpath or package subpath specifier that ends in `.ts`, `.tsx`, `.mts` or `.cts`, in a static import, an `export ... from`, a dynamic `import()` or an `import x = require()`. Strings that are not module specifiers are not judged.
  - Both are single-file rules, so they also export to Biome.

  It also gains the `build-output-imports` pack. Its `dist-import-specifier` rule fails a relative specifier that climbs out of the importing directory into another directory's `dist` segment, an absolute specifier with a `dist` segment, and a package specifier whose subpath has a `dist` segment. It is a single-file rule and exports to Biome.

  gritlint gains the `tsconfig-roles` pack, which keeps tsconfig files to a closed set of roles.

  - `tsconfig-file-name` is a path rule: a `tsconfig*.json` other than `tsconfig.json`, `tsconfig.app.json`, `tsconfig.node.json`, `tsconfig.test.json` or `tsconfig.build.json` fails, and `tsconfig.base.json` passes only at the repository root.
  - `tsconfig-solution-file` fails a `tsconfig.json` that lacks `"files": []` or declares `include`.
  - `tsconfig-reference-outside-package` fails a `tsconfig.json` reference with a `..` segment or an absolute path.
  - `tsconfig-dom-with-runtime-types` fails one `tsconfig*.json` whose own `compilerOptions` lists `DOM` in `lib` and `node` or `@cloudflare/workers-types` in `types`.
  - Four multifile rules join the files of one directory: `tsconfig-role-unreferenced` (a role file its `tsconfig.json` does not reference), `tsconfig-role-include-overlap` (the same `include` string in two role configs without `exclude`), and `tsconfig-dom-extends-runtime-types` and `tsconfig-runtime-types-extend-dom` (DOM and runtime types that meet through a same-directory `extends`). An `extends` that climbs to another directory or names a package is not followed.

## 0.3.0

### Patch Changes

- gritlint gains `gritlint lsp` and `gritlint export biome`, and `gritlint check` recognizes every multifile rule.

  - `gritlint lsp` serves one error diagnostic per violation in each open document over the Language Server Protocol on stdio, from its unsaved text. It loads what `gritlint check` loads, refuses `initialize` with `check`'s text when `check` would refuse, and reports a file the engine cannot scan or read as a diagnostic.
  - `gritlint export biome` lists which enabled rules export as Biome GritQL plugins; `--rule <ruleId>` prints one. Only single-file `css`, `json` and `js` rules export, so every bundled rule lists as `refused export-multifile`. Plugins are verified in gritlint's engine, not in Biome.
  - `gritlint check` runs a rule whose `multifile` block follows a comment or definition per directory, like every multifile rule, instead of over every file of its language at once.

## 0.2.0

### Patch Changes

- `cell-architecture/service-exports-no-layer` now reports a `*.service.ts` module that imports a driver (`node:*`, a Node built-in, `@effect/platform-*`, `@effect/sql-*`, `@effect/ai-*`, or a reviewed database client or vendor SDK) through a static import, a re-export, `import()` or `import x = require(...)`, and an import that renames a `*Layer` or `*Live` binding. A pure `static readonly layer` (`layerTest`, `layerConfig`) on the Service class now passes. Bumping gritlint can add findings for driver imports and remove findings for pure static layers; the `nextAction` says to move the driver import and its Layers into a module beside the service that only composition roots and tests import. Each reported violation now points at the offending node, every bundled rule names a reason code and a next action, and `--format json` is a versioned document. New formats: `concise`, `github` and `github-summary`. To upgrade:

  1. Open each of your rule files with a `---` block declaring `reasonCode` (kebab-case) and `nextAction`; `locate` is optional and no other key is allowed, so drop any `title:` line. Otherwise the run exits 2.
  2. Read JSON as `{ "schemaVersion": 1, ... }`: `rule` is now `ruleId`, `path` and `line` move into `location` (`path`, plus an optional `range`), and `files_selected` is now `filesSelected`. `gritlint schema --report` prints the schema.
  3. In every bad fixture case, commit `expected-locations.txt`: one line per reported violation, `<ruleId> <path>[:<line>:<column>-<line>:<column>]`. gritlint now ships as an npm-style tarball that the flake builds as its `gritlint-tarball` output. A project installs it from the tarball file, with no registry and no network. The tarball carries static binaries for linux-x64 and linux-arm64 and a node launcher that runs the one for the host. On any other platform, `gritlint` exits 2 and names the two platforms it supports. When gritlint refuses a pack parameter name in its config, the error now gives the reason: the name is empty, or the name is not a GritQL identifier. Before this, every refused name, an empty one included, was reported as not being a GritQL identifier. Bundled rules report configs they used to miss, and stop false reports:

  - Every bundled rule can check files at the repository root, so a single-package repository is no longer skipped. For `presetFiles` and `sharedVitestConfigFile`, start the value with `(?:.*/)?`, as the pack README shows, to include root files.
  - `source-resolution/vitest-conditions` requires the source condition in both `resolve.conditions` and `ssr.resolve.conditions`, as its next action said.
  - `source-resolution/tsconfig-paths` reports a `paths` key under the package's own name (`@acme/app/*`), not only the bare name.
  - `vitest-conditions`, `tsconfig-condition` and `tsconfig-preset-module-mode` accept the source condition anywhere in a list (such as after `...defaultClientConditions`), and the last accepts module modes in any letter case.

  Upgrading can surface new reports; fix each as its next action says. gritlint now parses a TypeScript object type or interface whose next member, on a new line, is a generic call signature (the shape Effect's `dual` overloads take), so such a module is judged instead of refusing the run. A target the engine cannot scan still refuses the run with exit 2, and stderr now carries one uncolored line with a reason code and a next action, the same in every format:

  - `ERROR gritlint: <file>:<line>:<column>: target-does-not-parse: ...` when the file does not parse;
  - `ERROR gritlint: <file>: target-too-large: ...` when the file is over the engine's 1,000,000-byte limit (before this, it was reported as a syntax error at 1:1);
  - `ERROR gritlint: <file>: target-not-scanned: ...` for any other engine log on the file.

  Stderr is colored only when it is a terminal. A consumer that matched the old `target file ... does not parse` message matches the reason code instead.

## 0.1.0

### Patch Changes

- The first release from systemfsoftware/gritlint. gritlint runs GritQL rule packs over a repository's config files. It ships as this repository's Nix flake, `packages.<system>.gritlint`, sandboxed by bubblewrap, and as an npm-style tarball, `gritlint-tarball`, holding static binaries for linux-x64 and linux-arm64 and a node launcher. It was imported from the systemfsoftware monorepo at `df908ddfe497e53c1c03b92519a96c913c441a58`.
