# vitest-scripts

One rule that splits a package's Vitest unit and integration scripts.

| Rule | Refuses |
| :-- | :-- |
| `vitest-scripts-split` | A package's Vitest scripts that do not use the `test` and `test:integration` project split, or a package under an application folder that lacks `test:integration`. |

## Parameters

- `applications` (required): a GritQL path pattern for the folders that hold
  applications, for example `r"(?:apps|services)/.*"`. A package under those
  folders must have `test:integration`.

```json
{
  "packs": {
    "vitest-scripts": { "applications": "r\"(?:apps|services)/.*\"" }
  }
}
```
