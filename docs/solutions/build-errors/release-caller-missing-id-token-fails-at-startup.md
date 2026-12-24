---
title: The release run fails at startup when the caller does not grant id-token write
date: 2026-12-24
category: build-errors
module: gritlint
problem_type: build_error
component: tooling
symptoms:
  - "Release runs on main end in startup_failure with no jobs"
root_cause: config_error
resolution_type: config_change
severity: high
tags: [github-actions, reusable-workflow, permissions, id-token, release]
---

# The release run fails at startup when the caller does not grant id-token write

## Problem

Release runs on `main` ended in `startup_failure` with no jobs and no log.

## Cause

The publish job of the reusable `release.yml` in `pnpm-release-management` asks for `id-token: write`. A called
workflow cannot hold a permission its caller does not grant, and GitHub checks that before the run starts, even for a
repository that publishes nothing to npm.

## Fix

The caller grants `id-token: write` in every `permissions` block of `.github/workflows/release.yml`.

## Prevention

When moving the pinned revision of a reusable workflow, compare the permissions its jobs ask for with what the caller
grants.
