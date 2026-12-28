---
reasonCode: docs-explainer-misnamed
nextAction: Name the file <name>.{md,html}, flat in docs/explainers/.
---

# An explainer is a flat md or html file

`docs/explainers/` names files `<name>.{md,html}` and nothing nests below it.

```path
scope docs/explainers/.*
allow docs/explainers/[^/]+\.(?:md|html)
```
