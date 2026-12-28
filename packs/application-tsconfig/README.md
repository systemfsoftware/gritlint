# application-tsconfig

Rules that keep application tsconfigs loadable at run time.

| Rule | Refuses |
| :-- | :-- |
| `application-paths-never-name-declarations` | An application's tsconfig `paths` entry falling on a `.d.ts`, `.d.mts` or `.d.cts` file. |

## Parameters

- `applications` (required): a GritQL path pattern for the folders that hold
  applications, for example `r"(?:apps|services)/.*"`.

```json
{
  "packs": {
    "application-tsconfig": { "applications": "r\"(?:apps|services)/.*\"" }
  }
}
```
