---
"@systemfsoftware/gritlint": minor
---

Add four composable packs: `package-scripts` keeps package scripts local; `vitest-scripts` splits Vitest unit and integration scripts; `test-types` keeps `test-types/` tsconfigs in the canonical two-file shape; and `application-tsconfig` refuses application tsconfig `paths` entries that point at declaration files. `vitest-scripts` and `application-tsconfig` require an `applications` parameter naming the repository's application folders.
