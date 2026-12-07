import { chromium } from "playwright-core";
import { readFileSync } from "node:fs";

const base = process.env.REMOTE_URL ?? "http://127.0.0.1:8095";
const currentCode = () => readFileSync(process.env.REMOTE_CODE_FILE ?? "/tmp/remote_code", "utf8").trim();
const out = process.env.SHOTS_DIR ?? "../../../docs/screens";

const sizes = [
  { name: "phone", width: 390, height: 844 },
  { name: "phone_wide", width: 412, height: 900 },
  { name: "phone_small", width: 360, height: 640 },
  { name: "desktop", width: 1280, height: 800 },
];

const browser = await chromium.launch();
for (const s of sizes) {
  const ctx = await browser.newContext({ viewport: { width: s.width, height: s.height }, hasTouch: s.name !== "desktop", deviceScaleFactor: 2 });
  const page = await ctx.newPage();
  await page.goto(base);
  await page.screenshot({ path: `${out}/remote_pair_${s.name}.png` });
  const sideways = await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth);
  if (sideways) throw new Error(`pair screen scrolls sideways at ${s.name}`);

  await page.fill(".code", "000000");
  await page.click(".primary");
  await page.waitForSelector(".error:not(:empty)");
  await page.screenshot({ path: `${out}/remote_pair_wrong_${s.name}.png` });

  await page.fill(".code", currentCode());
  await page.click(".primary");
  await page.waitForSelector(".pad");
  await page.click(".dir.down");
  await page.click(".ok");
  await page.click(".play");
  await page.fill("#t", "orchestra");
  await page.waitForTimeout(300);
  await page.screenshot({ path: `${out}/remote_${s.name}.png` });
  const wide = await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth);
  if (wide) throw new Error(`remote scrolls sideways at ${s.name}`);
  const small = await page.evaluate(() =>
    [...document.querySelectorAll("button")].filter((b) => b.getBoundingClientRect().height < 44).map((b) => b.textContent),
  );
  if (small.length) throw new Error(`small tap targets at ${s.name}: ${small}`);
  await ctx.close();
}
await browser.close();
