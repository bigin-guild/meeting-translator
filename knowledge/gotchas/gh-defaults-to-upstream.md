---
type: gotcha
title: gh targets the upstream repo unless told otherwise
description: Pull requests opened with plain `gh pr create` go to the original author's repo, not ours.
tags: [git, github, release]
updated: 2026-12-03
---

# `gh` targets the upstream repo unless told otherwise

This checkout has `origin` set to our repo, but `gh` resolves the default repository to the original upstream (`gh repo view` prints it, default branch `master`). Plain `gh pr create` then fails with "No commits between main and …" or, worse, opens a pull request on the upstream repo.

Always pass the repo: `gh pr create --repo bigin-io/meeting-translator --base main …`, and the same for `gh pr view`, `gh pr checks` and `gh pr merge`. Or set it once per clone with `gh repo set-default bigin-io/meeting-translator`.
