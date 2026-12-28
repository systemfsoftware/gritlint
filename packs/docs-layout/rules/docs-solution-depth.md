---
reasonCode: docs-solution-misplaced
nextAction: Put the file exactly one category folder down: docs/solutions/<category>/<sanitized-problem-slug>.md.
---

# A solution sits exactly one category folder down

`docs/solutions/` holds files exactly one category folder down:
`<category>/<sanitized-problem-slug>.md`.

```path
scope docs/solutions/.*
allow docs/solutions/[^/]+/[^/]+
```
