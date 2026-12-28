---
reasonCode: docs-brainstorm-misnamed
nextAction: Name the file *-requirements.{md,html}, flat in docs/brainstorms/.
---

# A brainstorm is named *-requirements

`docs/brainstorms/` names files `*-requirements.{md,html}` and nothing nests
below it.

```path
scope docs/brainstorms/.*
allow docs/brainstorms/[^/]+-requirements\.(?:md|html)
```
