---
reasonCode: docs-plan-misnamed
nextAction: Name the file YYYY-MM-DD-HHMM-<type>-<descriptive-name>-plan[-N].{md,html}, flat in docs/plans/.
---

# A plan is named by its date, type and name

`docs/plans/` names files
`YYYY-MM-DD-HHMM-<type>-<descriptive-name>-plan[-N].{md,html}` and nothing nests
below it.

```path
scope docs/plans/.*
allow docs/plans/[0-9]{4}-[0-9]{2}-[0-9]{2}-[0-9]{4}-[a-z0-9]+(?:-[a-z0-9]+)*-plan(?:-[0-9]+)?\.(?:md|html)
```
