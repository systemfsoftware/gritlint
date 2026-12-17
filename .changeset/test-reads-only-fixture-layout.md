---
"@systemfsoftware/gritlint": patch
---

`gritlint test` reads only the rule files, pack manifests, pack rules and
fixture trees below the directory it tests. Files outside that layout, such as
installed dependencies, build output or binaries, no longer cost memory or time
and no longer fail the run, so `gritlint test` at a repository root finishes in
milliseconds instead of growing with the repository.
