#!/usr/bin/env node
// Saves a finished live demo run as the scenario's recording, which the demo
// replays (labeled "Recorded") when live launches can't run.
//
//   node scripts/record-demo.mjs <scenario> <run_id> [api]
//
// <api> defaults to http://localhost:8787, the local API. The run is read from
// GET /demo/runs/<run_id>, so it is already sanitized as visitors see it.
import { mkdir, writeFile } from "node:fs/promises";

const [scenario, runId, api = "http://localhost:8787"] = process.argv.slice(2);
if (!/^[a-z]$/.test(scenario ?? "") || !/^\d{13}-[0-9a-f]{7}$/.test(runId ?? "")) {
  console.error("usage: node scripts/record-demo.mjs <scenario a|b|c> <run_id> [api]");
  process.exit(1);
}

const response = await fetch(`${api.replace(/\/$/, "")}/demo/runs/${runId}`);
const body = await response.json().catch(() => ({}));
if (!response.ok) {
  console.error(`The API answered ${response.status}: ${body.message ?? "no message"}`);
  process.exit(1);
}
const { run } = body;
const going = ["queued", "analyzed", "planned", "dispatching", "executing"];
if (going.includes(run.status)) {
  console.error(`Run ${runId} is still ${run.status}. Record it once it has finished.`);
  process.exit(1);
}
if (!run.head_ref.startsWith(`demo/${scenario}-`)) {
  console.error(`Run ${runId} is from ${run.head_ref}, not scenario ${scenario}.`);
  process.exit(1);
}

const dir = new URL("../apps/web/public/demo/recordings/", import.meta.url);
await mkdir(dir, { recursive: true });
const file = new URL(`${scenario}.json`, dir);
const recording = { scenario, recorded_at: Math.floor(Date.now() / 1000), run };
await writeFile(file, `${JSON.stringify(recording, null, 2)}\n`);
console.log(`Saved ${run.status} run ${runId} as scenario ${scenario}'s recording: ${file.pathname}`);
