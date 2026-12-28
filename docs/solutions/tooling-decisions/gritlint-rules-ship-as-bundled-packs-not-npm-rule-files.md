---
title: Gritlint rules ship as bundled packs, not as npm rule files
date: 2026-12-28
category: tooling-decisions
module: gritlint
problem_type: tooling_decision
component: tooling
severity: medium
applies_when:
  - Adding a general convention to gritlint for other repositories to enable
  - Deciding whether a rule belongs in a bundled pack or an external rules package
tags: [gritlint, packs, rules, distribution, npm, release]
---

# Gritlint rules ship as bundled packs, not as npm rule files

## Context

**Wrong assumption:** a shared lint convention can ship as its own npm package of rule Markdown loaded through `gritlint.json`'s `rules` setting, the way ESLint shareable configs or rule plugins publish separately.

Gritlint resolves `rules` entries as filesystem paths relative to the configuration file, not as package specifiers. A rule loaded that way gets the id `local/<stem>` and carries no `requiredParams` manifest, no pack namespace, no pack fixture layout for `gritlint test` and no generated configuration-schema entry. Only a bundled pack under `packs/` has a `pack.json` manifest, rules embedded in the CLI at compile time, and fixtures checked by the bundled-pack tests. Distribution is not npm either: `release.jsonc` marks `@systemfsoftware/gritlint` private and releases it with tags and GitHub Releases, with Nix as the supported install route.

## Guidance

**How to spot it:** the proposed rule needs a pack namespace, parameters checked by the configuration schema, or fixtures run by `gritlint test`; or the proposal introduces an npm package while `release.jsonc` keeps the CLI private. External rules are for a single repository's private convention wired by path. They lose parameter validation and namespaced ids, and every consumer repeats the path wiring.

**What would have caught it:** trace where a rule id gets its namespace and where parameters are parsed before choosing a distribution model. `enabled_packs` maps configured pack names to `requiredParams`; rules loaded through `rules` skip both. `GritlintConfig::schema_for_packs` builds schema entries only from embedded packs, and the configuration-schema test compares the committed schema against that output, so a rule set shipped only as loose files has no schema entry and cannot satisfy the bundled-pack contract.

Put general conventions in a new or existing bundled pack: a pack directory with `pack.json`, rule files, a good and a bad fixture for each rule, a README, a listing in the pack table, a changeset and the regenerated configuration schema. Give each pack one job, and pass a repository-specific folder set as a required parameter rather than baking it in; split the pack when only one rule needs it instead of making the parameter optional. Release is one gritlint version, not a separately versioned rules package.

## Why This Matters

A convention outside the pack mechanism loses parameter validation, namespaced ids, fixture coverage and a single release artifact. Consumers add configuration paths instead of one pack name, and the rule can drift from the bundled CLI.

## When to Apply

When adding a rule intended for more than one repository, or when reviewing a proposal to distribute rules as an external package.
