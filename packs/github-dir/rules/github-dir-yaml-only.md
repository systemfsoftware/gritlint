---
reasonCode: github-dir-not-yaml
nextAction: Move the file out of .github/. Put a script beside the code it serves (for example ci/) and call it from the workflow; put CODEOWNERS at the repository root or under docs/.
---

# .github holds only YAML

Every file under `.github/` is a `.yml` or `.yaml` file: a workflow, a
composite action's `action.yml`, `dependabot.yml`, an issue form, or another
configuration file GitHub reads.

A script under `.github/` is code that decides what CI does, kept where the
repository's own tools do not look. Formatters, linters, type checks and
review tiers that cover the rest of the tree treat `.github/` as configuration,
so a shell script or a TypeScript file there changes the gate without passing
through the checks that hold every other script. Keep `.github/` to the files
GitHub requires to be there, and keep the code those files run with the rest of
the repository's code.

`CODEOWNERS` is not YAML, and GitHub also reads it at the repository root or
under `docs/`, so it moves out with the scripts.

```path
scope \.github/.*
allow \.github/.*\.ya?ml
```
