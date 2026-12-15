import { routes } from "./routes";
import type { DemoRecording } from "./api";

/** The public demo's three prepared changes to the sandbox storefront (PRD §15). */
export const demoScenarios = [
  {
    id: "a",
    title: "Presentation-only change",
    change: "Restyles the store heading and product list. No API, database or dependency changes.",
    expected: "The required baseline checks and a verified preview, nothing more. Waits for a maintainer's approval.",
  },
  {
    id: "b",
    title: "Database and checkout change",
    change: "A migration adds orders.currency and drops a legacy table; the checkout API returns the currency.",
    expected: "The policy adds migration and integration checks. The migration check reports the dropped column, which adds the data migration check in a new plan revision.",
  },
  {
    id: "c",
    title: "Vulnerable dependency fixture",
    change: "Pins lodash 4.17.20, a version with known high-severity advisories. Nothing imports it.",
    expected: "The required dependency scan fails, so the release gate stays blocked. No approval can override it.",
  },
] as const;

export const demoRoutes = {
  run: (runId: string) => `${routes.demo}/runs/${encodeURIComponent(runId)}`,
  recording: (scenario: string) => `${routes.demo}/recordings/${encodeURIComponent(scenario)}`,
};

/**
 * A recording of a real run, saved with `scripts/record-demo.mjs` into
 * `public/demo/recordings/<scenario>.json`. `null` when there's none.
 */
export async function loadRecording(scenario: string): Promise<DemoRecording | null> {
  if (!/^[a-z]$/.test(scenario)) return null;
  try {
    const response = await fetch(`/demo/recordings/${scenario}.json`, { cache: "no-store" });
    if (!response.ok) return null;
    return (await response.json()) as DemoRecording;
  } catch {
    return null;
  }
}
