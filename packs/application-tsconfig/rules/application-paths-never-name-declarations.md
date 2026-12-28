---
reasonCode: application-path-names-a-declaration-file
nextAction: Delete the alias and let the package's exports map resolve it.
---

# An application's tsconfig paths never name a .d.ts

An application's runtime loader follows `paths` at run time, so an alias to a
`.d.ts` loads a module with no runtime exports and the deploy fails on the first
named import.

```grit
language json

multifile {
  file($name, $body) where {
    $name <: applications(),
    $name <: r"(?:.*/)?tsconfig[^/]*\.json",
    $body <: contains `"paths": $paths` where {
      $paths <: r"[\s\S]*\.d\.[cm]?ts\"[\s\S]*"
    }
  }
}
```
