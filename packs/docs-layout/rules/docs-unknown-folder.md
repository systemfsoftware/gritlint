---
reasonCode: docs-unknown-folder
nextAction: Move the file into one of brainstorms/, plans/, solutions/, ideation/, explainers/, pulse-reports/.
---

# docs/ holds only the known folders

`docs/<folder>/` must be one of the known folders. Allowed: brainstorms/, plans/,
solutions/, ideation/, explainers/, pulse-reports/.

```path
scope docs/[^/]+/.*
allow docs/(?:brainstorms|plans|solutions|ideation|explainers|pulse-reports)/.*
```
