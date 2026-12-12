// A Wallet Standard wallet (the dev-only test wallet, ?devwallet=new) takes a brand-new player from connect to a summon on a local validator.
import { chromium } from "playwright-core";
import { mkdirSync } from "node:fs";
import { Connection, Keypair, LAMPORTS_PER_SOL, PublicKey } from "@solana/web3.js";
const URL = process.env.APP_URL ?? "http://localhost:5173/";
const SHOTS = process.env.SHOTS ?? "shots";
mkdirSync(SHOTS, { recursive: true });
const conn = new Connection(process.env.RPC_URL ?? "http://127.0.0.1:8999", "confirmed");
const browser = await chromium.launch({ executablePath: process.env.CHROME });
const errors = [];
const passed = [];
const ok = (m) => { passed.push(m); console.log("ok:", m); };

const ctx = await browser.newContext({ viewport: { width: 1280, height: 860 } });
const p = await ctx.newPage();
p.on("pageerror", (e) => errors.push(`pageerror: ${e.message}`));
p.on("console", (m) => m.type() === "error" && errors.push(`console: ${m.text().slice(0, 300)}`));
const done = async (label) => {
  const st = p.locator(".status").filter({ hasText: new RegExp(`${label}(: done| failed)`) });
  await st.waitFor({ timeout: 90_000 });
  const text = await st.innerText();
  if (text.includes("failed")) throw new Error(text);
  await p.getByRole("button", { name: "Dismiss" }).last().click().catch(() => {});
  ok(label);
};
const tab = async (name) => { await p.getByRole("navigation").getByRole("button", { name }).click(); await p.waitForTimeout(500); };

await p.goto(`${URL}?devwallet=new`);
await p.getByRole("button", { name: "Connect wallet" }).click();
const modal = p.getByRole("dialog", { name: "Connect a wallet" });
await modal.getByRole("button", { name: /Dev Test Wallet/ }).waitFor();
await modal.getByText("Not installed. Get it").first().waitFor();
await modal.getByRole("button", { name: /Play instantly \(burner\)/ }).waitFor();
await p.screenshot({ path: `${SHOTS}/w1-modal.png` });
ok("modal lists the detected Wallet Standard wallet, install links and the burner option");

await modal.getByRole("button", { name: /Dev Test Wallet/ }).click();
await p.locator(".wl-chip").waitFor();
await p.locator(".wl-chip").click();
const address = (await p.locator(".wl-drop .wl-addr").innerText()).trim();
await p.screenshot({ path: `${SHOTS}/w2-menu.png` });
ok(`connected as ${address}`);
await p.keyboard.press("Escape");

await tab("Wallet");
await p.getByText(/Low SOL/).waitFor();
await conn.confirmTransaction(await conn.requestAirdrop(new PublicKey(address), 5 * LAMPORTS_PER_SOL), "confirmed");
await p.getByText(/Low SOL/).waitFor({ state: "detached", timeout: 30_000 });
ok("low SOL banner clears once the wallet is funded");

await p.getByRole("button", { name: /^Get 50 test USDC$/ }).first().click();
await done("Get 50 test USDC");
await p.getByRole("button", { name: "Register" }).click();
await done("Register");
await p.locator("#amt").fill("20");
await p.getByRole("button", { name: "Buy 20 MONO" }).click();
await done("Buy 20 MONO");
await tab("Summon");
await p.getByRole("button", { name: /^Summon ×1 for 10 MONO/ }).click();
const result = p.getByRole("dialog", { name: "Summon result" });
await result.waitFor({ timeout: 60_000 });
await result.locator('.flip[data-flipped="true"] .tcg').first().waitFor({ timeout: 30_000 });
await p.screenshot({ path: `${SHOTS}/w3-summoned.png` });
ok("Summon ×1 signed through the Wallet Standard adapter and revealed a hero");
await result.getByRole("button", { name: "Done" }).click();

// A reload reconnects the remembered wallet; the dev wallet is new each load, so only the choice is checked.
await p.reload();
await p.getByRole("button", { name: /Connect wallet|Connecting/ }).or(p.locator(".wl-chip")).first().waitFor();
ok("reload keeps the page healthy with a remembered wallet");

// A wallet that rejects the signature gives a plain message and sends nothing.
await p.goto(`${URL}?devwallet=demo&devreject=1`);
await p.getByRole("button", { name: "Connect wallet" }).or(p.locator(".wl-chip")).first().waitFor();
if (await p.getByRole("button", { name: "Connect wallet" }).count()) { await p.getByRole("button", { name: "Connect wallet" }).click(); await p.getByRole("button", { name: /Dev Test Wallet/ }).click(); }
await p.locator(".wl-chip").waitFor();
await tab("Wallet");
await p.getByRole("button", { name: /^Get 50 test USDC$|Test USDC again/ }).first().waitFor();
await p.evaluate(() => localStorage.removeItem("monomons-faucet"));
await p.reload();
await p.locator(".wl-chip").waitFor({ timeout: 15_000 });
await tab("Wallet");
await p.getByRole("button", { name: /^Get 50 test USDC$/ }).click();
await p.locator(".status.err").getByText(/You cancelled the request in your wallet/).waitFor({ timeout: 15_000 });
await p.screenshot({ path: `${SHOTS}/w4-rejected.png` });
ok("rejected signature shows 'You cancelled the request in your wallet'");

const bad = errors.filter((e) => !/User rejected|cancelled the request/.test(e));
console.log(bad.length ? `ERRORS:\n${bad.join("\n")}` : "no console errors beyond the deliberate rejection");
await browser.close();
process.exit(bad.length ? 1 : 0);
