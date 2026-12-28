---
reasonCode: docs-solution-unknown-category
nextAction: Move the file into a solution category folder: build-errors, test-failures, runtime-errors, performance-issues, database-issues, security-issues, ui-bugs, integration-issues, logic-errors, developer-experience, workflow-issues, best-practices, documentation-gaps, architecture-patterns, design-patterns, tooling-decisions, conventions.
---

# A solution category is one of a closed set

`docs/solutions/<category>/` must use one of the known categories. Allowed:
build-errors, test-failures, runtime-errors, performance-issues, database-issues,
security-issues, ui-bugs, integration-issues, logic-errors, developer-experience,
workflow-issues, best-practices, documentation-gaps, architecture-patterns,
design-patterns, tooling-decisions, conventions.

```path
scope docs/solutions/[^/]+/[^/]+
allow docs/solutions/(?:build-errors|test-failures|runtime-errors|performance-issues|database-issues|security-issues|ui-bugs|integration-issues|logic-errors|developer-experience|workflow-issues|best-practices|documentation-gaps|architecture-patterns|design-patterns|tooling-decisions|conventions)/[^/]+
```
