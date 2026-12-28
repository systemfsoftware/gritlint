# package-scripts

Two rules that keep a package's scripts inside the package and split Vitest unit
and integration scripts.

| Rule | Refuses |
| :-- | :-- |
| `package-scripts-stay-home` | A package script that leaves its folder, asks git for the repository root, runs `turbo`, or selects another package through a package-manager flag. |
| `vitest-scripts-split` | A package's Vitest scripts that do not use the `test` and `test:integration` project split, or a package under an application folder that lacks `test:integration`. |

## Parameters

- `applications` (required): a GritQL path pattern for the folders that hold
  applications, for example `r"(?:apps|services)/.*"`. `vitest-scripts-split`
  requires `test:integration` in those folders; `package-scripts-stay-home`
  needs no path knowledge.

```json
{
  "packs": {
    "package-scripts": { "applications": "r\"(?:apps|services)/.*\"" }
  }
}
```
