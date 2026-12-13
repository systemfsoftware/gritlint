---
"@systemfsoftware/gritlint": minor
---

`gritlint check` derives what a rule requires before it runs and skips work that
cannot match: a single-file rule's required `$filename` path pattern, the name
patterns each multifile part needs in a directory, the literal a rule's `where`
clause requires (including `or` alternatives), and only the body of
`file($name, $body)` as file text. Reports stay byte-identical. On a large
TypeScript monorepo the check's CPU falls about a quarter, and a file the
filters skip is still parsed for its refusal, so a malformed target still
refuses the run.
