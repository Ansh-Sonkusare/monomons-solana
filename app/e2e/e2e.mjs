import { chromium } from "playwright-core";
import { readFileSync, mkdirSync } from "node:fs";
const W = JSON.parse(readFileSync("wallets.json", "utf8"));
const URL = "http://localhost:5173/";
mkdirSync("shots", { recursive: true });
const browser = await chromium.launch({ executablePath: process.env.CHROME });
const errors = [];

async function open(name, secret) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 } });
  await ctx.addInitScript(([s]) => { localStorage.setItem("monomons-burner", s); localStorage.setItem("monomons-wallet", "burner"); }, [JSON.stringify(secret)]);
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(`${name} pageerror: ${e.message}`));
  page.on("console", (m) => m.type() === "error" && errors.push(`${name} console: ${m.text().slice(0, 300)}`));
  await page.goto(URL);
  return page;
}
const tab = (p, name) => p.getByRole("navigation").getByRole("button", { name }).click();
async function act(p, button, label) {
  await button.click();
  await p.locator(".status").filter({ hasText: new RegExp(`${label}(: done| failed)`) }).waitFor({ timeout: 60_000 });
  const text = await p.locator(".status").innerText();
  if (text.includes("failed")) throw new Error(`${label}: ${text}`);
  console.log("ok:", label);
  await p.waitForTimeout(800);
}
const shot = (p, n) => p.screenshot({ path: `shots/${n}.png`, fullPage: true });

const a = await open("A", W.A), b = await open("B", W.B);
for (const [p, n] of [[a, "A"], [b, "B"]]) {
  await tab(p, "Wallet");
  await act(p, p.getByRole("button", { name: "Register" }), "Register");
}
await act(a, a.getByRole("button", { name: /^Buy 50 MONO$/ }), "Buy 50 MONO");
await a.getByText("150.00").first().waitFor({ timeout: 15_000 });
await shot(a, "1-wallet");

await tab(a, "Collection");
await a.locator(".card").filter({ hasText: "Epic" }).first().waitFor();
const epic = a.locator(".card").filter({ hasText: "Epic" }).first();
await epic.getByLabel("Price in USDC").fill("5");
await act(a, epic.getByRole("button", { name: "List" }), "List");
await shot(a, "2-collection");

await tab(b, "Collection");
const listing = b.locator(".card").filter({ hasText: "USDC" }).filter({ hasText: "Epic" }).first();
await listing.waitFor({ timeout: 15_000 });
await act(b, listing.getByRole("button", { name: "Buy" }), "Buy");
await b.locator(".panel").first().locator(".card").filter({ hasText: "Epic" }).waitFor({ timeout: 15_000 });
await shot(b, "3-bought");

await tab(a, "Arena");
await a.getByRole("button", { name: /Challenge with Common/ }).waitFor({ timeout: 15_000 });
await act(a, a.getByRole("button", { name: /Challenge with Common/ }), "Create challenge");
await tab(b, "Arena");
await b.locator(".card").filter({ hasText: "Common" }).first().click();
const accept = b.getByRole("button", { name: "Accept" });
await accept.waitFor({ timeout: 15_000 });
await act(b, accept, "Accept challenge");
await shot(b, "4-duel");

let turns = 0;
for (; turns < 40; turns++) {
  await Promise.all([a.reload(), b.reload()]);
  await a.waitForTimeout(1500);
  if (await a.getByText(/Victory|Defeat/).count() || await b.getByText(/Victory|Defeat/).count()) break;
  const pa = a.getByRole("button", { name: "Attack", exact: true }), pb = b.getByRole("button", { name: "Attack", exact: true });
  const mover = (await pa.count()) ? a : (await pb.count()) ? b : null;
  if (!mover) { if (!(await a.getByText("PvP duel").count())) break; continue; }
  const special = mover.getByRole("button", { name: "Special", exact: true });
  const btn = (await special.count()) ? special : mover.getByRole("button", { name: "Attack", exact: true });
  const label = (await special.count()) ? "Special" : "Attack";
  await act(mover, btn, label);
  if (await mover.getByText(/Victory|Defeat/).count()) { await shot(mover, "5-result"); break; }
}
console.log("duel turns", turns, "A sees:", (await a.locator(".notice").allInnerTexts()).join(" | "));
await shot(a, "6-arena-after");

await tab(b, "Arena");
await b.reload();
await b.locator(".card").filter({ hasText: "Epic" }).first().click();
const slimeRow = b.locator("tr").filter({ hasText: "Slime" });
console.log("B epic vs slime button:", await slimeRow.getByRole("button").innerText());
await a.reload(); await tab(a, "Arena");
await a.locator(".card").filter({ hasText: "Common" }).first().click();
await act(a, a.locator("tr").filter({ hasText: "Slime" }).getByRole("button", { name: "Fight" }), "Fight Slime");
await a.getByText("PvE vs Slime").waitFor({ timeout: 15_000 });
await shot(a, "7-pve");
console.log("errors:", errors.length ? errors : "none");
await browser.close();
