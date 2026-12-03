---
type: gotcha
title: tailwind-merge drops or keeps custom token utilities
description: Custom text-* and rounded-* utilities from @theme must be registered in cn(), or merges go wrong silently.
tags: [ui, tailwind, shadcn]
updated: 2026-12-03
---

# tailwind-merge and custom token utilities

**Symptom.** A class passed to a shadcn component has no effect, with no error:
- `text-label` next to `text-muted-foreground` disappears, so the text falls back to the component's size;
- `rounded-item` doesn't replace the component's `rounded-lg`, so both stay and the CSS order decides.

**Cause.** `cn()` runs tailwind-merge, which only knows Tailwind's default scale. An unknown `text-<name>` is read as a
colour, so it conflicts with the real colour class and one of them is dropped. An unknown `rounded-<name>` isn't
recognised as a radius, so it doesn't override the default.

**Fix.** Register every custom role in `ui/src/lib/utils.ts` (`extendTailwindMerge`, `theme.text` and
`theme.radius`) in the same change that adds it to `@theme` in `globals.css`. Don't work around it with `!`.

**Naming.** A size role must not share a name with a colour token: `text-caption-source` would be both a size and a
colour, which is why the source-line size is `text-caption-sm`.
