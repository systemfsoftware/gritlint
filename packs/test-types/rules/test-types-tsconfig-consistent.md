---
reasonCode: test-types-tsconfig-inconsistent
nextAction: Give `test-types/tsconfig.test.json` the shared shape: `composite`, `declaration`, `declarationMap` and `emitDeclarationOnly` false; `noEmit` and `incremental` true; `"tsBuildInfoFile": "../node_modules/.cache/tsconfig.test-types.tsbuildinfo"`; an `extends`; and `"."` in `include`.
---

# Every `test-types/tsconfig.test.json` has the same shape

Each package's type tests are checked by the same two tools: the type-aware
linter and tstyche. Drift between copies of this file let the linter build one
project and tstyche another, and let a copied template leave `declarationMap` or
`incremental` behind. The shared settings:

- `composite`, `declaration`, `declarationMap` and `emitDeclarationOnly` are
  `false`: a test project computes no declarations (`tsconfig-roles`'
  `tsconfig-test-declarations` already requires the first, second and fourth).
- `noEmit` and `incremental` are `true`, and `tsBuildInfoFile` is
  `../node_modules/.cache/tsconfig.test-types.tsbuildinfo`. Typecheck's turbo
  outputs cover `node_modules/.cache/tsconfig.*.tsbuildinfo`.
- `extends` is present, so the project inherits its package's compiler options
  including the source condition.
- `include` contains `"."`, so the directory's own `*.tst.ts` files belong to the
  project.

A file may carry package-specific options beside these (`rootDir`, `types`,
`customConditions`, `paths`, `jsx`) and may extend `../tsconfig.app.json`,
`../tsconfig.node.json`, `../tsconfig.test.json` or a shared preset.

The rule cannot see a `test-types/` directory that has none of these files
(gritlint joins files that exist), or an `extends` target in another directory.

```grit
language json
multifile {
  file($name, $body) where {
    $name <: r"(?:.*/)?test-types/tsconfig\.test\.json",
    $body <: contains `{ $... }` as $root where {
      $root <: not within or { pair(), array() },
      $root <: or {
        not contains `"extends": $_`,
        not contains `"include": $include` where {
          $include <: contains `"."`
        },
        not contains `"composite": false`,
        not contains `"declaration": false`,
        not contains `"declarationMap": false`,
        not contains `"emitDeclarationOnly": false`,
        not contains `"noEmit": true`,
        not contains `"incremental": true`,
        not contains `"tsBuildInfoFile": $expectedBuildInfo` where {
          $expectedBuildInfo <: r"\"\.\./node_modules/\.cache/tsconfig\.test-types\.tsbuildinfo\""
        },
        contains `"composite": true`,
        contains `"declaration": true`,
        contains `"declarationMap": true`,
        contains `"emitDeclarationOnly": true`,
        contains `"noEmit": false`,
        contains `"incremental": false`,
        contains `"tsBuildInfoFile": $buildInfo` where {
          $buildInfo <: not r"\"\.\./node_modules/\.cache/tsconfig\.test-types\.tsbuildinfo\""
        }
      }
    }
  }
}
```
