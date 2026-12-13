---
title: A regex escape is not the text it spells, so its payload cannot be a required literal
date: 2026-12-13
category: logic-errors
module: gritlint_core
problem_type: logic_error
component: tooling
symptoms:
  - "a rule whose pattern contains \\x41, \\u0041, \\pL or \\n stops reporting a file that really matches, with no error and no zero-file warning"
  - "the same tree reports the finding with the previous binary and stays clean after the skip-before-parse change"
root_cause: logic_error
resolution_type: code_fix
severity: high
related_components:
  - crates/gritlint_core/src/decode.rs
tags: [gritql, regex, escapes, soundness, prefilter, literal-derivation]
---

# A regex escape is not the text it spells, so its payload cannot be a required literal

## The wrong assumption

When a rule's pattern guarantees text a file must contain, a file lacking that
text cannot match, so the check may skip it before parsing. The assumption that
went wrong is that a backslash escape contributes its own letters: it does not.
`\x41` is `A`, `\u0041` is `A`, `\pL` is "a letter", `\n` is a newline. Only
punctuation escapes (`\.`, `\*`, `\(`) mean themselves.

Reading `\x41bcdefgh` as the text `41bcdefgh` invents a requirement the rule
never made. The derivation lives in the `gritlint_core` crate, behind
`ParsedRule::text_literals` and `ParsedRule::text_any`, which `decide` reads to
choose a step's files. A file containing `Abcdefgh` matches; it lacks `41bcdefgh`; it is
skipped; its finding disappears.

## Why the mistake stays silent

A skip-before-parse filter fails by removing a file that *does* match. Nothing
downstream can tell: the report only says what was found, the skipped file is not
named, and no parse diagnostic appears because the file's syntax is fine. A
corpus with no findings therefore looks identical whether the filter is sound or
not, and a clean run is not evidence.

## How to spot it next time

- For any derivation of "text this pattern requires", treat every regex
  metacharacter as guaranteeing *something other than itself* until proven
  otherwise: escapes, character classes, alternation, anchors, quantifiers and
  lookarounds.
- Confidence test for each shape the derivation accepts: name an input the
  pattern accepts that the derived requirement would reject. If one exists, the
  shape must bail rather than guess.
- A prefilter's test must be a positive control — a corpus that really violates
  the rule, compared between the filtering and unfiltered binaries. Identity on a
  zero-finding corpus proves nothing.

## What would have caught it

A shape test asserting that `\x41bcdefgh`, `\u0041bcdefgh`, `\pLbcdefg` and
`\nbcdefgh` each derive no literal, or a positive-control corpus holding a rule
whose pattern contains a letter escape plus a file that matches only through it.
