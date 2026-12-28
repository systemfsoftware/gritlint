---
reasonCode: vitest-scripts-not-split
nextAction: Set `"test": "vitest run --project test --passWithNoTests"` and, in an application folder, `"test:integration": "vitest run --project integration --passWithNoTests"`; extra flags or `&& <step>` may follow each.
---

# A package runs unit and integration tests through the same two scripts

A package with a `test` or `test:integration` script has `test`, and a package
under an application folder (as matched by the pack's `applications` parameter)
has both; they run vitest's two projects:
`"test": "vitest run --project test --passWithNoTests"` and
`"test:integration": "vitest run --project integration --passWithNoTests"`.
Flags or a `&& <step>` may follow, and `test:integration` may set environment
variables first. Turbo's `test` task then never runs an integration test and its
`test:integration` task runs every one, and a package with no tests of a kind
passes instead of failing.

```grit
language json

multifile {
  file($name, $body) where {
    $name <: r".*/package\.json",
    $body <: contains `"scripts": $scripts` where {
      $scripts <: or { contains `"test": $_`, contains `"test:integration": $_` },
      $scripts <: or {
        not contains `"test": $_`,
        $_ where {
          $name <: applications(),
          $scripts <: not contains `"test:integration": $_`
        },
        contains `"test": $unit` where {
          $unit <: not r"\"vitest run --project test --passWithNoTests(?: .*)?\""
        },
        contains `"test:integration": $integration` where {
          $integration <: not r"\"(?:[A-Z_]+=.* )?vitest run --project integration --passWithNoTests(?: .*)?\""
        }
      }
    }
  }
}
```
