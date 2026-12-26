import { chromium } from "playwright-core";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const page_url = "file://" + resolve(process.env.VIEWER_FILE ?? "dist/index.html");
const nsec = readFileSync(process.env.VIEWER_KEY_FILE ?? "/tmp/rv-nsec", "utf8").trim();
const out = process.env.SHOTS_DIR ?? "/tmp/rv-shots";
const wanted = process.env.VIEWER_LOG_WORD ?? "stall";

const sizes = [
  { name: "phone", width: 390, height: 844 },
  { name: "phone_wide", width: 412, height: 900 },
  { name: "desktop", width: 1280, height: 800 },
];

const fail = (why: string): never => {
  throw new Error(why);
};

const browser = await chromium.launch(
  process.env.VIEWER_BROWSER ? { executablePath: process.env.VIEWER_BROWSER } : {},
);
for (const s of sizes) {
  const ctx = await browser.newContext({ viewport: { width: s.width, height: s.height } });
  const page = await ctx.newPage();
  const outside: string[] = [];
  page.on("request", (r) => {
    const u = r.url();
    if (!u.startsWith("file:") && !u.startsWith("blob:") && !u.startsWith("data:")) outside.push(u);
  });
  const sideways = async (where: string) => {
    const wide = await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth);
    if (wide) fail(`${where} scrolls sideways at ${s.name}`);
  };
  const clipped = async (where: string) => {
    const cut = await page.evaluate(() =>
      [...document.querySelectorAll("button, input, h1")]
        .filter((el) => {
          const r = el.getBoundingClientRect();
          return r.width > 0 && (r.left < -0.5 || r.right > window.innerWidth + 0.5);
        })
        .map((el) => el.textContent || el.tagName),
    );
    if (cut.length) fail(`${where} at ${s.name}: off screen ${JSON.stringify(cut)}`);
  };

  await page.goto(page_url);
  await sideways("the key screen");
  await clipped("the key screen");
  await page.screenshot({ path: `${out}/gate_${s.name}.png` });

  await page.fill("#key", "nsec1nope");
  await page.click("button[type=submit]");
  await page.waitForSelector(".bad");
  const refused = await page.textContent(".bad");
  if (!refused?.includes("nsec")) fail(`a bad key said: ${refused}`);
  if (outside.length) fail(`a refused key still reached ${outside[0]}`);

  await page.fill("#key", nsec);
  await page.click("button[type=submit]");
  await page.waitForSelector(".row", { timeout: 30000 });
  await sideways("the list");
  await clipped("the list");
  const rows = await page.locator(".row").count();
  await page.screenshot({ path: `${out}/list_${s.name}.png` });

  await page.locator(".row").last().click();
  await page.waitForSelector("pre", { timeout: 30000 });
  const tabs = await page.locator(".tabs button").allTextContents();
  await page.locator(".tabs button", { hasText: "tvbench.log" }).click();
  await page.fill("input[type=search]", wanted);
  const shown = (await page.textContent("pre")) ?? "";
  const count = await page.textContent(".tools .note");
  await sideways("an open report");
  await clipped("an open report");
  await page.screenshot({ path: `${out}/open_${s.name}.png` });

  const stored = await page.evaluate(() => localStorage.length + sessionStorage.length + document.cookie.length);
  if (stored !== 0) fail("the page stored something");
  const hosts = [...new Set(outside.map((u) => new URL(u).host))].sort();
  const leaked = outside.filter((u) => u.includes(nsec) || u.startsWith("http:"));
  if (leaked.length) fail(`the key or a plain http request left the page: ${leaked[0]}`);

  await page.click("header button");
  await page.waitForSelector("#key");
  const after = await page.inputValue("#key");
  if (after !== "") fail("the key field kept the key after Lock");

  console.log(
    JSON.stringify({
      size: s.name,
      reports: rows,
      tabs,
      filter: count,
      line: shown.slice(0, 70),
      contacted: hosts.length,
      blob_hosts: hosts.filter((h) => !outside.find((u) => new URL(u).host === h)?.startsWith("ws")),
    }),
  );
  await ctx.close();
}
await browser.close();
