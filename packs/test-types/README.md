# test-types

Two rules that keep each package's `test-types/` tsconfigs in the canonical
two-file shape.

| Rule | Refuses |
| :-- | :-- |
| `test-types-solution-file` | A `test-types/tsconfig.json` that is not a single reference to `./tsconfig.test.json`. |
| `test-types-tsconfig-consistent` | A `test-types/tsconfig.test.json` whose compiler options, extends or include differ from the shared shape. |

## Parameters

None. Enable the pack with `{}`.
