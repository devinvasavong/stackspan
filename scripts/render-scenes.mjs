#!/usr/bin/env node
// Renders the faux Stackspan scenes (apps/web/components/stage) as high-resolution
// PNGs: each scene's final frame, at 4x, transparent outside its rounded corners,
// in its desktop design and its phone design.
//
//   node scripts/render-scenes.mjs [base-url] [out-dir]
//
// <base-url> defaults to http://localhost:3000, the web app, which serves each
// scene at /stage/<name>. <out-dir> defaults to docs/media/scenes.
// Needs Google Chrome and playwright-core, which the repo does not install:
//   npm install --no-save --prefix scripts playwright-core

import { mkdirSync } from "node:fs";

const [base = "http://localhost:3000", out = "docs/media/scenes"] = process.argv.slice(2);

let chromium;
try {
  ({ chromium } = await import("playwright-core"));
} catch {
  console.error("playwright-core is not installed. Run: npm install --no-save --prefix scripts playwright-core");
  process.exit(1);
}

// Design widths, from each scene's <Stage width>; 358 is every phone design's width
const SCENES = { replan: 720, approve: 720, "gate-blocked": 560, policy: 560, activity: 560 };
const SCALE = 4;

mkdirSync(out, { recursive: true });
const browser = await chromium.launch({ channel: "chrome" });
try {
  for (const [name, width] of Object.entries(SCENES)) {
    for (const [suffix, w] of [["", width], ["-phone", 358]]) {
      // The page pads the stage by 16px; reduced motion shows the final frame
      const context = await browser.newContext({ viewport: { width: w + 32, height: 900 }, deviceScaleFactor: SCALE, reducedMotion: "reduce", colorScheme: "light" });
      const page = await context.newPage();
      await page.goto(`${base.replace(/\/$/, "")}/stage/${name}`, { waitUntil: "networkidle" });
      await page.addStyleTag({ content: "html, body, main { background: transparent !important; }" });
      await page.evaluate(() => document.fonts.ready);
      const stage = page.locator("#example .ss-stage").first();
      await stage.waitFor();
      await page.waitForTimeout(800);
      const path = `${out}/${name}${suffix}.png`;
      await stage.screenshot({ path, omitBackground: true, animations: "disabled" });
      console.log(path);
      await context.close();
    }
  }
} finally {
  await browser.close();
}
