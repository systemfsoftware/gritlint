---
reasonCode: docs-ideation-misnamed
nextAction: Name the file YYYY-MM-DD-<topic>-ideation.{md,html}, flat in docs/ideation/.
---

# An ideation is named by its date and topic

`docs/ideation/` names files `YYYY-MM-DD-<topic>-ideation.{md,html}` and nothing
nests below it.

```path
scope docs/ideation/.*
allow docs/ideation/[0-9]{4}-[0-9]{2}-[0-9]{2}-[a-z0-9]+(?:-[a-z0-9]+)*-ideation\.(?:md|html)
```
