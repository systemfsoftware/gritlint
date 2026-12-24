---
title: A release PR waited in front of the merge queue for a check that never ran
date: 2026-12-24
category: tooling-decisions
module: .mergify.yml
problem_type: tooling_decision
component: development_workflow
severity: medium
applies_when:
  - A queue condition names a check from a pull_request workflow
  - A release PR is approved and green but is never queued
tags:
  - mergify
  - merge-queue
  - release
  - workflow-approval
---

# A release PR waited in front of the merge queue for a check that never ran

## Context

The release workflow opens its PR with the workflow token, so the PR's `pull_request` runs stop at
`action_required` until someone approves them. The release workflow dispatches only `ci.yml` on the release branch.
The `default` queue rule required `changeset · shared tooling` to report success or skipped, which only the held
`pull_request` run produces, so an approved, green release PR was never queued.

## Guidance

A queue condition must name a check that every PR of that queue reports. The condition on the intent check also
accepts a `changeset-release/*` head. The review gate, both Nix builds and the tarball comparison still apply to the
release PR.

A `changeset-release/*` head is a name, not proof that the commits are a release: a pull request on such a branch
can enter the queue without the intent check's result. It still needs the review gate.

## Prevention

Before adding a queue condition, read the check runs on the latest release PR's head and confirm the named check is
among them.
