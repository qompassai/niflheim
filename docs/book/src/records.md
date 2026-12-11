# The design records — briefs, reports, FULL-DESIGN

The root of the repo carries a paper layer most projects keep in a
wiki: `FULL-DESIGN.md` and, per floor, a `FLOORn-BRIEF.md` and a
`FLOORn-STEP-REPORT.md`.

## The pattern

- A **brief** is written *before* the work: scope, contracts, gates.
  It is the build's specification, addressed to whoever (or whatever)
  executes it.
- A **step report** is written *after*: what actually happened,
  evidence, deviations. Where a report and its brief disagree, the
  report is the truth and the disagreement is the lesson.
- **FULL-DESIGN** is the constitution above both: curriculum, strata
  map, game design. It changes rarely and by amendment, not by drift.

## Why in the repo

Records that live outside the tree stop describing it. In-repo
records version with the code they describe, are reviewable in the
same diffs, and survive the project changing homes. The cost is a
root directory that looks like a filing cabinet — eighteen floor
documents beside the manifest. This book is the layer that makes that
cabinet navigable: the records are the *evidence*, this book is the
*explanation*, and `lib.rs`'s doc comment is the *summary*. Three
depths, one truth, each pointing at the others.

## A warning the records themselves teach

The README describes the project as "in design; production has not
yet begun" — while the tree contains nine floors of built, tested
game. Documents lag code in every project; the discipline is to
*notice* it in the open (as this chapter and the release chapter do)
rather than to quietly edit the past. When you find a stale claim,
correct it in a new commit that says it was stale — the estate calls
that rule 13, and it is why these records can be trusted where they
have not been corrected.
