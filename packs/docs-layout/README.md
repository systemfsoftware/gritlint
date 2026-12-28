# docs-layout

Rules that keep a repository's `docs/` tree to six folders — `brainstorms/`,
`plans/`, `solutions/`, `ideation/`, `explainers/` and `pulse-reports/` — and
hold each file to its folder's naming and depth convention.

| Rule | Enforces |
| :-- | :-- |
| `docs-brainstorm-name` | A file in `docs/brainstorms/` is named `*-requirements.{md,html}`, flat in that folder. |
| `docs-explainer-name` | A file in `docs/explainers/` is named `<name>.{md,html}`, flat in that folder. |
| `docs-ideation-name` | A file in `docs/ideation/` is named `YYYY-MM-DD-<topic>-ideation.{md,html}`, flat in that folder. |
| `docs-plan-name` | A file in `docs/plans/` is named `YYYY-MM-DD-HHMM-<type>-<descriptive-name>-plan[-N].{md,html}`, flat in that folder. |
| `docs-pulse-report-name` | A file in `docs/pulse-reports/` is named `YYYY-MM-DD_HH-MM.md`, flat in that folder. |
| `docs-root-file` | No file sits directly under `docs/`; files live in one of the six folders. |
| `docs-solution-category` | A file in `docs/solutions/` sits under one of the known category folders. |
| `docs-solution-depth` | A file in `docs/solutions/` sits exactly one category folder down. |
| `docs-solution-name` | A solution file's name is a lowercase kebab-case `.md` slug. |
| `docs-unknown-folder` | `docs/` holds only the six known folders; no other folder exists under it. |

The pack takes no parameters.
