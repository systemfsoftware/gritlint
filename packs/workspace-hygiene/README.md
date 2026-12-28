# workspace-hygiene

Five rules that keep a workspace's package scripts, stack tsconfigs and type-test
configs local to the package they belong to.

| Rule | Refuses |
| :-- | :-- |
| `package-scripts-stay-home` | A package script that leaves its folder, asks git for the repository root, runs `turbo`, or selects another package through a package-manager flag. |
| `vitest-scripts-split` | A package's Vitest scripts that do not use the `test` and `test:integration` project split, or a stack that lacks `test:integration`. |
| `stack-paths-never-name-declarations` | A stack's tsconfig `paths` entry falling on a `.d.ts`, `.d.mts` or `.d.cts` file. |
| `test-types-solution-file` | A `test-types/tsconfig.json` that is not a single reference to `./tsconfig.test.json`. |
| `test-types-tsconfig-consistent` | A `test-types/tsconfig.test.json` whose compiler options, extends or include differ from the shared shape. |

`vitest-scripts-split` and `stack-paths-never-name-declarations` judge files
under a fixed `stacks/` folder. A repository with no `stacks/` folder has
nothing for those two rules to check.

## Parameters

None. Enable the pack with `{}`.
