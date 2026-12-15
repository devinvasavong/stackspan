# Stackspan stage scenes

Faux Stackspan screens for publication (Builder Center article images, README,
video) and a future landing page. Built with the stageshow kit
(`components/stageshow-kit`, MIT) in the product's own look
(`stackspan-look.css`: indigo action color, ember brand mark, DM Sans/DM Mono).

| Scene | Kind | Wide | Phone (`compact`) | Story |
|---|---|---|---|---|
| `ReplanDemo` | Animation, plays once in view | 720 × 400 | 358 × 388 | The migration check reports `legacy_newsletter.email` dropped; the plan gains a data migration check at revision 2; status rolls to Awaiting approval |
| `ApproveDemo` | Animation with cursor, once | 720 × 400 | 358 × 440 | A maintainer approves; status rolls to Release-ready; the manifest arrives, stored in the S3 evidence bucket |
| `GateBlockedCard` | Still | 560 × 340 | 358 × 356 | Run #3 blocked by the dependency scan (lodash 4.17.20); Approve unavailable |
| `PolicyCard` | Still | 560 × 340 | 358 × 356 | Policy version 3: always-required checks, the schema-change rule, maintainer approval |
| `ActivityCard` | Still | 560 × 340 | 358 × 356 | Activity log with the plan revision selected and the recorded reason |

Each scene scales to its container. Wrap it in `ClientStage` (as
`app/stage/[scene]/page.tsx` does): a stage picks its wide or phone design by
measuring the container, which the server can't do, so a server render shows
the wide design on a phone for a frame before it swaps.

Capture any scene at `/stage/<name>` (`replan`, `approve`, `gate-blocked`,
`policy`, `activity`). That route sits outside the dashboard shell, is not
linked from the app and is marked noindex.

## Gold examples copied

- `payout-flow` for `ReplanDemo`: a cursorless system story with overlapping beats.
- `hero-demo` for `ApproveDemo`: named targets and a cursor that presses a real `Button`.
- `static-card` for the three stills: a window pinned top-left, bleeding right and
  bottom, with a satellite over the sidebar's filler. The active nav item is marked
  by weight, not a pill.

## What was checked

- `film.mjs --gate` at 1280 and 390 for both animations: `rehearsal passed` on the
  final build.
- The reduced-motion poster for both animations at 1280 and 390 (the payoff frame).
- Stills filmed at 1280 and 390, with framing, gutter and stack findings fixed.
  Stills have no motion to gate.

## Host adaptation in the gate

The gate's "kit override" check recognises kit CSS by a `/kit/` file path.
Next bundles CSS into hashed chunks, so the kit's own `phone.css` rules were
reported as overrides. The copy of `film-checks.mjs` used here skips rules
inside `@layer stageshow`, where all kit CSS lives. No scene restyles a kit
part's geometry.

## Not checked

- Dark theme: the scenes are light only.
- Sizes other than 1280 and 390 (they scale, but were only filmed at those).
- Safari and Firefox: filmed in Chrome only.
- The digest `sha256:4be1c0…9c07` and the durations are illustrative, not from
  a real run.
