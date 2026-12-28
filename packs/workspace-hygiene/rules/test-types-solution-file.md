---
reasonCode: test-types-solution-file
nextAction: Make `test-types/tsconfig.json` a reference-only solution file: `"files": []` and one reference `{"path": "./tsconfig.test.json"}`, with no `compilerOptions`, `extends` or `include`.
---

# A test-types `tsconfig.json` only points at `tsconfig.test.json`

Type-aware linting and tstyche look for the nearest `tsconfig.json`, and both
follow its `references`. A `test-types/tsconfig.json` that lists one
`./tsconfig.test.json` reference lets both tools read the type tests' own
settings (`test-types/tsconfig.test.json`). Any other shape makes one tool
compile the type tests in a different project, or in none.

Keep compiler options in `test-types/tsconfig.test.json`, never in the solution
file. `tsconfig-roles` already requires `files: []` and no `include` for every
solution config; this rule narrows the `test-types/` one to one reference and no
`compilerOptions` or `extends`.

```grit
language json
multifile {
  file($name, $body) where {
    $name <: r"(?:.*/)?test-types/tsconfig\.json",
    $body <: contains `{ $... }` as $root where {
      $root <: not within or { pair(), array() },
      $root <: or {
        not `{ $..., "files": [], $... }`,
        not `{ $..., "references": [ { "path": "./tsconfig.test.json" } ], $... }`,
        `{ $..., "compilerOptions": $_, $... }`,
        `{ $..., "extends": $_, $... }`,
        `{ $..., "include": $_, $... }`,
        `{ $..., "references": $refs, $... }` where {
          $refs <: not `[ $ref ]` where {
            $ref <: contains `"path": "./tsconfig.test.json"`
          }
        }
      }
    }
  }
}
```
