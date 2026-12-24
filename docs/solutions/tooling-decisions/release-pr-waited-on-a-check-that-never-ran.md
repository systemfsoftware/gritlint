---
title: A queue condition assumed every PR reports the check it names
date: "2026-12-24"
category: tooling-decisions
module: gritlint
problem_type: tooling_decision
component: tooling
severity: medium
applies_when:
  - Adding a check to a queue rule's conditions
  - A release PR is approved, its visible checks are green, and it is never queued
tags:
  - mergify
  - merge-queue
  - release
  - workflow-approval
---

# A queue condition assumed every PR reports the check it names

## Context

The wrong assumption: a check from a `pull_request` workflow reports on every pull request, so a queue condition may
require it to be success or skipped. A release PR is opened with the workflow token, so its `pull_request` runs stop
at `action_required` and report nothing. Only workflows the release flow dispatches report on it. An absent check is
neither success nor skipped, so the PR waits outside the queue while every check it does show is green.

## Guidance

A queue condition may name only a check that every PR of that queue reports. For a check that release PRs do not
report, accept the `changeset-release/*` head beside it. The head is a name, not proof that the commits are a release,
so the review condition on that queue is what still guards such a PR.

How to spot it: merge protections read satisfied, the queue check reads "Waiting for queue conditions", and its
unticked condition names a check missing from the head's check runs. The held run appears only in the Actions list for
that head.

## Why This Matters

The failure is silent: nothing turns red. It surfaces only when someone asks why an approved release never published.

## When to Apply

Before adding a queue condition, read the check runs on the latest release PR's head and confirm the named check is
among them.

## Related

- [A release caller without id-token fails before any job starts](../build-errors/release-caller-missing-id-token-fails-at-startup.md):
  the other release failure that leaves no red check on a pull request.
