// Two seeded players (demo and rival) drive the v4 app in Chromium against a local validator (see .claude/skills/verify).
import { chromium } from "playwright-core";
import { mkdirSync } from "node:fs";
const URL = process.env.APP_URL ?? "http://localhost:5173/";
const SHOTS = process.env.SHOTS ?? "shots";
mkdirSync(SHOTS, { recursive: true });
const browser = await chromium.launch({ executablePath: process.env.CHROME });
const errors = [];
const passed = [];

async function open(name, who) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 860 } });
  await ctx.addInitScript((w) => localStorage.setItem("monomons-wallet", w), who);
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(`${name} pageerror: ${e.message}`));
  page.on("console", (m) => m.type() === "error" && errors.push(`${name} console: ${m.text().slice(0, 300)}`));
  await page.goto(URL);
  return page;
}
const tab = async (p, name) => { await p.getByRole("navigation").getByRole("button", { name }).click(); await p.waitForTimeout(600); };
async function act(p, button, label) {
  await button.click();
  await p.locator(".status").filter({ hasText: new RegExp(`${label}(: done| failed)`) }).waitFor({ timeout: 90_000 });
  const text = await p.locator(".status").innerText();
  if (text.includes("failed")) throw new Error(`${label}: ${text}`);
  passed.push(label);
  await p.getByRole("button", { name: "Dismiss" }).last().click().catch(() => {});
  await p.waitForTimeout(800);
}
const shot = (p, n) => p.screenshot({ path: `${SHOTS}/${n}.png`, fullPage: true });
const hero = (p, id, panel = 0) => p.locator(".mk .gx-panel").nth(panel).locator(`.tcg[data-hero="${id}"]`).first();
const expectCount = async (loc, n, what) => { await loc.first().waitFor({ timeout: 20_000 }); const got = await loc.count(); if (got !== n) throw new Error(`${what}: expected ${n}, got ${got}`); passed.push(what); };

const a = await open("demo", "demo"), b = await open("rival", "rival");

await tab(a, "Summon");
await expectCount(a.locator(".sm-row"), 16, "Summon deck lists 16 heroes");
await a.locator('[data-meter="5★"]').getByText("58 / 90").waitFor();
await a.locator('[data-guaranteed="true"]').waitFor();
passed.push("Summon shows demo pity 58/90 and the 50/50 guarantee");
await shot(a, "01-summon");

await tab(a, "Collection");
await expectCount(a.locator(".mk .gx-panel").first().locator(".tcg"), 9, "Collection shows 6 owned heroes and 3 loaners");
await hero(a, 101).getByText("Burn 40% (3 turns)").first().waitFor();
await shot(a, "02-collection");

await tab(a, "Wallet");
await act(a, a.getByRole("button", { name: /^Buy 50 MONO$/ }), "Buy 50 MONO");
await a.getByText("150.00").first().waitFor({ timeout: 15_000 });
await shot(a, "03-wallet");

// Summon x1 reveals from the SlotHashes target slot on a plain local validator.
await tab(a, "Summon");
await act(a, a.getByRole("button", { name: /^Summon ×1 for/ }), "Summon ×1");
const summoned = a.getByRole("dialog", { name: "Summon result" });
await summoned.waitFor({ timeout: 15_000 });
await summoned.locator('.flip[data-flipped="true"] .tcg').first().waitFor({ timeout: 15_000 });
await shot(a, "03b-summoned");
await summoned.getByRole("button", { name: "Done" }).click();
await tab(a, "Wallet");
await a.getByText("140.00").first().waitFor({ timeout: 15_000 });
passed.push("Summon ×1 revealed a hero and burned 10 MONO");

await tab(a, "Collection");
await hero(a, 103).getByLabel("Price in MONO").fill("5");
await act(a, hero(a, 103).getByRole("button", { name: "List" }), "List");
await act(a, hero(a, 103).getByRole("button", { name: "Cancel listing" }), "Cancel listing");
await hero(a, 103).getByLabel("Price in MONO").fill("5");
await act(a, hero(a, 103).getByRole("button", { name: "List" }), "List");
await shot(a, "04-listed");

await tab(b, "Summon");
await b.locator("[data-pending]").waitFor({ timeout: 15_000 });
passed.push("Rival's in-flight 10-pull shows as pending");
await shot(b, "05a-pending");
await tab(b, "Collection");
const listing = hero(b, 103, 1);
await listing.waitFor({ timeout: 15_000 });
await shot(b, "05-marketplace");
await act(b, listing.getByRole("button", { name: "Buy" }), "Buy");
await hero(b, 103, 0).waitFor({ timeout: 15_000 });
await shot(b, "06-bought");

// PvP: demo's Seravine challenges, rival's Korrath accepts, both play the best legal move until the battle closes.
const pick = (p, id) => p.locator(`.ar-pick[data-hero="${id}"]`).first().click();
await tab(a, "Arena"); await tab(b, "Arena");
await pick(a, 101);
await act(a, a.getByRole("button", { name: /^Challenge with/ }), "Create challenge");
await shot(a, "07-challenge");
await pick(b, 102);
await b.getByRole("button", { name: "Accept" }).waitFor({ timeout: 20_000 });
await act(b, b.getByRole("button", { name: "Accept" }), "Accept challenge");
for (const p of [a, b]) await p.locator('.stage[data-battle="pvp"]').waitFor({ timeout: 20_000 });
await shot(a, "08-duel-start");
let skillLocked = false, logged = false, finisher = null;
for (let i = 0; i < 200 && !finisher; i++) {
  for (const [name, p] of [["demo", a], ["rival", b]]) {
    for (const m of ["Burst", "Skill", "Basic"]) {
      const btn = p.locator(`.slot[data-move="${m}"]:not([disabled])`);
      if (await btn.count()) {
        await act(p, btn, m);
        if (m === "Skill") skillLocked = await p.locator('.slot[data-move="Skill"]').getAttribute("class").then((c) => !!c?.includes("locked")).catch(() => false) || skillLocked;
        break;
      }
    }
    if (await p.locator(".ar-result").count()) finisher = name;
  }
  if (i === 2) { logged = (await a.locator(".combatlog div").count()) > 1; await shot(a, "09-duel-mid"); }
  await a.waitForTimeout(400);
}
if (!finisher) throw new Error("duel never settled");
if (!logged) throw new Error("combat log stayed empty");
passed.push(`PvP duel settled (${finisher} sent the last move) with a combat log`);
const verdict = await (finisher === "demo" ? a : b).locator(".ar-result").innerText();
await shot(finisher === "demo" ? a : b, "10-duel-result");
passed.push(`Result banner: ${verdict.split("\n")[0]}`);

// PvE: each round commits a move and resolves it from the SlotHashes target slot, until the battle settles.
await a.reload(); await tab(a, "Arena");
await pick(a, 301);
await act(a, a.locator('.ar-enemy[data-enemy="1"]').getByRole("button", { name: "Fight" }), "Fight Slime");
await a.locator('.stage[data-battle="pve"]').waitFor({ timeout: 20_000 });
await shot(a, "11-pve");
let rounds = 0;
for (; rounds < 80 && !(await a.locator(".ar-result").count()); rounds++) {
  const resolve = a.getByRole("button", { name: "Resolve round" });
  if (await resolve.count()) { await act(a, resolve, "Resolve round"); continue; }
  for (const m of ["Burst", "Skill", "Basic"]) {
    const btn = a.locator(`.slot[data-move="${m}"]:not([disabled])`);
    if (await btn.count()) { await act(a, btn, m); break; }
  }
  if (rounds === 1) await shot(a, "12-pve-mid");
}
if (!(await a.locator(".ar-result").count())) throw new Error(`PvE never settled after ${rounds} rounds`);
passed.push(`PvE settled after ${rounds} rounds: ${(await a.locator(".ar-result").innerText()).split("\n")[0]}`);
await shot(a, "13-pve-result");

console.log("passed:", passed.join(", "));
if (errors.length) { console.log("errors:\n" + errors.join("\n")); process.exitCode = 1; }
await browser.close();
