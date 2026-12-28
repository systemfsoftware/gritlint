---
reasonCode: docs-solution-misnamed
nextAction: Name the file <sanitized-problem-slug>.md: lowercase words joined by hyphens.
---

# A solution is named by a kebab-case slug

A file in a solution category folder names itself
`<sanitized-problem-slug>.md`.

```path
scope docs/solutions/(?:build-errors|test-failures|runtime-errors|performance-issues|database-issues|security-issues|ui-bugs|integration-issues|logic-errors|developer-experience|workflow-issues|best-practices|documentation-gaps|architecture-patterns|design-patterns|tooling-decisions|conventions)/[^/]+
allow docs/solutions/(?:build-errors|test-failures|runtime-errors|performance-issues|database-issues|security-issues|ui-bugs|integration-issues|logic-errors|developer-experience|workflow-issues|best-practices|documentation-gaps|architecture-patterns|design-patterns|tooling-decisions|conventions)/[a-z0-9]+(?:-[a-z0-9]+)*\.md
```
