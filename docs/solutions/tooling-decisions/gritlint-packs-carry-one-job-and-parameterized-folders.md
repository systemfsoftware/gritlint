---
title: Gritlint packs carry one job and take repository folders as required parameters
date: "2026-12-28"
category: tooling-decisions
module: gritlint
problem_type: tooling_decision
component: tooling
severity: medium
applies_when:
  - Grouping several lint rules into one bundled gritlint pack
  - A rule filters files by a folder that differs between repositories
  - Making a pack parameter optional because only one of its rules needs it
  - Splitting a pack when only one of its rules needs a repository folder
tags:
  - gritlint
  - packs
  - parameters
  - composition
  - fixtures
---

# Gritlint packs carry one job and take repository folders as required parameters

## Context

**Wrong assumption:** one pack can hold every rule for a topic, with the repository's own application folder baked into the rule's file filter, and an existing pack name can be kept as an alias while it is split.

A folder name is repository configuration, not rule logic: baking it in makes the rule source a branch of one repository's tree, and leaving it optional lets a consumer enable the pack with no filter and get silence instead of a finding. Grouping a rule that needs repository folders with one that needs none forces a repository with no such folders to invent one. Keeping a pack alias after a release is held ships two copies of the same rules under different names; there are no consumers to preserve.

## Guidance

**How to spot it:** a rule source or fixture contains a literal folder that names one repository's layout; a pack's `requiredParams` is empty while one of its rules calls a path predicate; a parameter is optional only because some rules in the same pack ignore it; or a pack would need an exemptions list to be useful.

Name a pack for one job, give it the smallest rule set that shares the same parameter contract, and pass repository-specific folder sets as required parameters defined like other pack parameters. Split rules with a different parameter contract into separate packs, even when they share a topic: the rule with no folder input stays in a parameter-free pack, so its consumers need not invent a folder. Do not add an alias or a second copy; delete the old pack, its schema entry and its changeset, and replace the changeset so release notes name only the new packs. Prove each parameter value with fixtures for two distinct folder names and a prefix decoy that is not a match.

**What would have caught it:** read each rule's path filter before grouping: a literal folder name is repository configuration. Check that a pack with a parameter cannot be enabled without it (`requiredParams` plus the schema's `required` list), and that no rule in the pack ignores the parameter in a way that could have been a separate pack. Run the pack's fixtures against more than one configured folder set; a pack that only passes with its author's tree has not proven the parameter boundary.

## Why This Matters

Composable packs let a repository opt into the checks it wants. Hard-coded folders, optional parameters and aliases couple every consumer to one tree and make a pack's name promise more than it delivers; a required parameter makes the repository layout an explicit input and gives a configuration error on omission instead of a quiet pass.

## When to Apply

When adding a rule to gritlint that filters on repository layout, or splitting an unreleased pack whose rules have different configuration needs.
