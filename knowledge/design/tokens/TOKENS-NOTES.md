---
type: reference
title: UI v2 design tokens, approval notes
description: Version, approver and source hashes of the approved UI v2 token set, with the decisions behind it.
tags: [design, ui, tokens]
updated: 2026-12-03
---

# UI v2 design tokens

- Version: v1 (playground iteration v8)
- Date: 2026-12-03
- Approved by: product lead (danhnguyensr), on the Token Playground of the real shadcn components, light and dark
- Change: `docs/sdlc/changes/2026-12-03-l-ui-v2-design.md`
- Evidence: `.sdlc/state/2026-12-03-l-ui-v2-design/ui/playground-tokens-{1440,768}-{light,dark}.png`

## Source files

Hashes (sha256) as committed. The approved key screens added `text-caption-sm`, `animate-level` and the subtle
destructive alert; the review round after them wired the radius roles into components, added `Badge variant="success"`
and `Toggle variant="pill"` (both the look already approved on the screens), redeclared the semantic `var()` aliases in
`.dark`, and removed the unused toast component.

| File | sha256 |
|---|---|
| `ui/src/styles/globals.css` | `81a55cc6037c809babe88e4770aa2b8691b0b6f81b910fb446cb8af3e652753b` |
| `ui/src/lib/utils.ts` | `dc2cf729fbc69c3358763be272f4cb91b5778fcfd2c59260d759f6c49c84005c` |
| `ui/src/components/ui/*.tsx` (22 files, concatenated, sorted by name) | `fedb4e910e042fecbeb25e1e5a1fe56d79afe00cd80c3164f1b78e8de23412ce` |

## Decisions

- **Primary colour violet** (`--violet-600` light, `--violet-400` dark): chosen for "innovation" in a meeting and
  translation product, and kept clear of the status colours. Five role shades: `--primary-subtle`, `-disabled`, base,
  `-hover`, `-active`; dark mode inverts so hover gets lighter.
- **No borders.** Hierarchy comes from surface steps (light: canvas 0.93 < card white; dark: background 0.13 < card
  0.21 < popover 0.27) and four elevation levels (`shadow-e1`..`e4`). Components keep a transparent border so Windows
  high-contrast mode can still draw edges; invalid and focus states keep a coloured ring as the state cue.
- **Fields are plain fills** (`--input`, gray-100 light, 0.27 dark): no bottom line, no shadow; focus shows the ring.
  Field labels are `text-label` in `--muted-foreground` so the value reads first.
- **`--control-off`** for unselected control parts (switch track, slider track, checkbox edge): 3.37:1 on card in
  light, 4.13:1 in dark.
- **Status set**: destructive, success, warning, info, each with solid, `-foreground`, `-subtle` and
  `-subtle-foreground`; every pair passes AA in both themes.
- **Radius by role**: base 12px for controls (buttons, fields, tabs), `rounded-card` 16 for cards, dialogs and large
  panels (transcript, Notes, caption panel), `rounded-tile` 12 for icon tiles and inset groups, `rounded-popover` 12
  for menus and select lists, `rounded-item` 8 for rows, menu items and key caps. Screens use these utilities, not the
  generic `rounded-sm`..`2xl` steps.
- **One exception to no borders**: rows inside a settings group are separated by a `--muted` divider, because a long
  list of label-and-control rows reads as one block without it.
- **Variants**: `Badge variant="success"` for a ready or valid status; `Toggle variant="pill"` for the compact bar's
  direction buttons.
- **Type scale by role** (`text-title` 20/28/600, `text-heading` 16/24/600, `text-body` 14/20/400, `text-label`
  13/18/500, `text-meta` 12/16/400, `text-caption` 24/1.35/500 for the overlay, resizable 18-40, and `text-caption-sm` 17px for the source line under it). One family, Geist
  with its Vietnamese subset; weights 400, 500, 600; numbers that change in place use `tabular-nums`. Sizes are rem
  so window zoom scales every role; 12px is the floor because of Vietnamese stacked diacritics. Components use only
  these roles. `cn()` registers the type roles and the radius roles with tailwind-merge, or a type role merged with a
  colour class is dropped and a radius role fails to override the component's default radius.
- **Icons**: HugeIcons Pro, stroke at rest and solid when on or selected; 16px beside 13-14px text, 20px in icon
  buttons, 24px in the compact bar; colour follows the text (muted at rest, foreground on hover, primary when on).
- **Increased contrast and reduced transparency** have answers: `prefers-contrast: more` darkens muted text and
  `--control-off` and outlines cards, fields and menus; `prefers-reduced-transparency` makes the caption background
  opaque.

## Caveats

- The caption overlay tokens live in `:root` only and are dark in both themes; their contrast is measured against
  the opaque `--caption-bg`. Over a bright video frame at 0.88 alpha the real contrast is a little lower.
- The Token Playground (`ui/src/playground/`) was scaffolded by the design-tokens skill and patched (oklch colour
  parsing, role shades, status badges, typography and icon sections; its baseline is read from `globals.css` itself
  and it injects only the tokens you edit); do not re-scaffold it with `--force`.
- Icons mean the action, never "AI" in general: no sparkles. AI features use the icon of what they do (summary: a
  list, re-translate: refresh, the AI settings section: a plug).
- The HugeIcons Pro source is a git-ignored local copy in `ui/icons/hugeicons` because the repository is public;
  only the icons listed in `ui/icons.json` ship, through `ui/src/icons/generated.ts`.
