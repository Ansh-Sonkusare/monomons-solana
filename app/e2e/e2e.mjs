// Two burner players drive the app in Chromium against a local validator (see README "Web app").
import { chromium } from "playwright-core";
import { readFileSync, mkdirSync } from "node:fs";
const W = JSON.parse(readFileSync("wallets.json", "utf8"));
const URL = process.env.APP_URL ?? "http://localhost:5173/";
const SHOTS = process.env.SHOTS ?? "shots";
mkdirSync(SHOTS, { recursive: true });
const browser = await chromium.launch({ executablePath: process.env.CHROME });
const errors = [];
const passed = [];

async function open(name, secret) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 860 } });
  await ctx.addInitScript(([s]) => { localStorage.setItem("monomons-burner", s); localStorage.setItem("monomons-wallet", "burner"); }, [JSON.stringify(secret)]);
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
const card = (p, tier) => p.locator(".card").filter({ hasText: tier }).first();

const a = await open("A", W.A), b = await open("B", W.B);
await shot(a, "01-banner");

for (const p of [a, b]) {
  await tab(p, "Wallet");
  await act(p, p.getByRole("button", { name: "Register" }), "Register");
}
await act(a, a.getByRole("button", { name: /^Buy 50 MONO$/ }), "Buy 50 MONO");
await a.getByText("150.00").first().waitFor({ timeout: 15_000 });
await shot(a, "02-wallet");

// Market: list, cancel, relist, then the other player buys.
await tab(a, "Collection");
await card(a, "Epic").waitFor();
await card(a, "Epic").getByLabel("Price in USDC").fill("5");
await act(a, card(a, "Epic").getByRole("button", { name: "List" }), "List");
await act(a, card(a, "Epic").getByRole("button", { name: "Cancel listing" }), "Cancel listing");
await card(a, "Epic").getByLabel("Price in USDC").fill("5");
await act(a, card(a, "Epic").getByRole("button", { name: "List" }), "List");
await shot(a, "03-collection-listed");
await tab(b, "Collection");
const listing = b.locator(".panel").nth(1).locator(".card").filter({ hasText: "Epic" });
await listing.waitFor({ timeout: 15_000 });
await shot(b, "04-marketplace");
await act(b, listing.getByRole("button", { name: "Buy" }), "Buy");
await b.locator(".panel").first().locator(".card").filter({ hasText: "Epic" }).waitFor({ timeout: 15_000 });
await shot(b, "05-bought");

// PvP: a challenge aimed at B, cancelled; then an open one that B accepts.
await tab(a, "Arena");
await a.getByLabel("Opponent address").fill(W.b);
await act(a, a.getByRole("button", { name: /Challenge with .*\(Common\)/ }), "Create challenge");
await a.getByRole("button", { name: "Cancel", exact: true }).waitFor({ timeout: 15_000 });
await act(a, a.getByRole("button", { name: "Cancel", exact: true }), "Cancel challenge");
await a.getByLabel("Opponent address").fill("");
await act(a, a.getByRole("button", { name: /Challenge with .*\(Common\)/ }), "Create challenge");
await tab(b, "Arena");
await card(b, "Common").click();
await b.getByRole("button", { name: "Accept" }).waitFor({ timeout: 15_000 });
await shot(b, "06-open-challenge");
await act(b, b.getByRole("button", { name: "Accept" }), "Accept challenge");

let turns = 0, shotMid = false;
for (; turns < 60; turns++) {
  await Promise.all([a.reload(), b.reload()]);
  await a.waitForTimeout(1500);
  const mover = (await a.getByRole("button", { name: "Attack", exact: true }).count()) ? a
    : (await b.getByRole("button", { name: "Attack", exact: true }).count()) ? b : null;
  if (!mover) { if (!(await a.getByText("PvP duel").count())) break; continue; }
  if (turns === 4 && !shotMid) { await shot(mover, "07-pvp-duel"); shotMid = true; }
  const special = mover.getByRole("button", { name: "Special", exact: true });
  const move = (await special.count()) && turns > 1 ? "Special" : turns % 3 === 1 ? "Guard" : "Attack";
  await mover.getByRole("button", { name: move, exact: true }).click();
  await mover.locator(".status").filter({ hasText: new RegExp(`${move}(: done| failed)`) }).waitFor({ timeout: 60_000 });
  const text = await mover.locator(".status").innerText();
  if (text.includes("failed")) throw new Error(`${move}: ${text}`);
  passed.push(`PvP ${move}`);
  await mover.waitForTimeout(800);
  if (await mover.getByText(/Victory|Defeat/).count()) { await shot(mover, "08-pvp-result"); break; }
}
const result = (await a.locator(".notice").allInnerTexts()).concat(await b.locator(".notice").allInnerTexts()).find((t) => /Victory|Defeat/.test(t));
console.log(`duel finished after ${turns + 1} moves:`, result);

// PvE: the tier cap, a fight started, then the timeout claim settles the loss.
await b.reload(); await tab(b, "Arena");
await card(b, "Epic").click();
const capText = await b.locator("tr").filter({ hasText: "Slime" }).getByRole("button").innerText();
if (capText !== "Tier too high") throw new Error(`tier cap not shown: ${capText}`);
passed.push("Tier cap shown");
await a.reload(); await tab(a, "Arena");
await card(a, "Common").click();
await act(a, a.locator("tr").filter({ hasText: "Slime" }).getByRole("button", { name: "Fight" }), "Fight Slime");
await a.getByText("PvE vs Slime").waitFor({ timeout: 15_000 });
await shot(a, "09-pve-battle");
const claim = a.getByRole("button", { name: "Claim timeout" });
for (let i = 0; i < 40 && !(await claim.count()); i++) { await a.waitForTimeout(3_000); await a.reload(); }
await shot(a, "10-pve-timeout");
await act(a, claim, "Claim timeout");
await a.getByText(/Defeat/).waitFor({ timeout: 15_000 });
await shot(a, "11-pve-settled");

console.log("passed:", passed.length, [...new Set(passed)].join(", "));
console.log("errors:", errors.length ? errors : "none");
await browser.close();
if (errors.length) process.exit(1);
