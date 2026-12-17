---
title: gritlint test read every file under its root before laying out the fixtures
date: 2026-12-17
category: performance-issues
module: gritlint
problem_type: performance_issue
component: tooling
symptoms:
  - "gritlint test with no argument, run at a repository root, grew past 8 GiB in about 12 s and was OOM-killed"
  - "gritlint test failed reading a .wasm file that is not UTF-8 under node_modules"
root_cause: wrong_api
resolution_type: code_fix
severity: high
related_components:
  - crates/gritlint_core/src/shell.rs
  - apps/gritlint/src/main.rs
tags: [gritlint-test, fixtures, memory, read-tree]
---

# gritlint test read every file under its root before laying out the fixtures

## Problem

`gritlint test [DIR]` defaults `DIR` to `.`. The command built its input with `shell::read_tree`, which walks the
whole directory, follows no ignore file, and reads every file into a `String`. The fixture layout then consumes only a
small part of that tree. Run at a repository root, it read `node_modules`, `.git`, build output and binaries into memory.
In a repository with about 9,000 tracked files and a full `node_modules`, the process passed 8 GiB in 11.6 s under a
memory cap. A file that is not UTF-8 ends the run with an I/O error instead.

`gritlint check` is unaffected: it uses `shell::walk`, which honours `.gitignore` and skips `node_modules` and `.git`.

## Solution

`shell::read_fixture_tree` reads only what `decode::fixture_layout` consumes:

- the rule files and `pack.json` directly under the root, for the consumer layout;
- for each child directory holding `pack.json`, its rule files, its `rules/` directory and its `fixtures/` tree;
- the root's `fixtures/` tree, in full.

`shell::read_tree` stays for embedding the bundled packs, which needs every file. Pointed at a repository root,
`gritlint test` now fails fast on the first root Markdown file that is not a rule, which names the real mistake: the
root is not a rules directory.

## How to spot it

A command that takes a directory and defaults it to `.` is run at a repository root sooner or later. If its reader does
not mirror the decoder's shape, memory grows with the repository, not with the input the command uses.

## Prevention

- A reader feeding a decoder reads the shape that decoder consumes, never the whole tree under a user-supplied root.
- Gate: the fixture test `a_root_reads_no_file_outside_its_rules_and_fixtures` puts files that are not UTF-8 beside the
  fixtures, in `node_modules` and in a deep source folder. With `read_tree` the test fails, and with
  `read_fixture_tree` it passes.
