---
reasonCode: docs-pulse-report-misnamed
nextAction: Name the file YYYY-MM-DD_HH-MM.md, flat in docs/pulse-reports/.
---

# A pulse report is named by its date and time

`docs/pulse-reports/` names files `YYYY-MM-DD_HH-MM.md` and nothing nests below
it.

```path
scope docs/pulse-reports/.*
allow docs/pulse-reports/[0-9]{4}-[0-9]{2}-[0-9]{2}_[0-9]{2}-[0-9]{2}\.md
```
