// Two seeded players (demo and rival) drive the v4 app in Chromium against a local validator (see .claude/skills/verify).
import { chromium } from "playwright-core";
import { mkdirSync, readFileSync } from "node:fs";
import { Connection, Keypair, PublicKey } from "@solana/web3.js";
import { getAssociatedTokenAddressSync } from "@solana/spl-token";
const URL = process.env.APP_URL ?? "http://localhost:5173/";
const SHOTS = process.env.SHOTS ?? "shots";
mkdirSync(SHOTS, { recursive: true });
// Chain-side checks read balances straight from the validator.
const conn = new Connection(process.env.RPC_URL ?? "http://127.0.0.1:8999", "confirmed");
const PROGRAM = new PublicKey(JSON.parse(readFileSync(new globalThis.URL("../../idl/monomons-v4.json", import.meta.url), "utf8")).address);
const pda = (...seeds) => PublicKey.findProgramAddressSync(seeds.map((x) => Buffer.from(x)), PROGRAM)[0];
const MINT = pda("mono_mint"), VAULT = pda("season_vault");
const tokens = async (k) => Number((await conn.getTokenAccountBalance(k)).value.amount) / 1e6;
const monoOf = (owner) => tokens(getAssociatedTokenAddressSync(MINT, owner, true));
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
// The Calling overlay opens on its own once a reveal confirms. `mode` "skip" jumps to the summary; "play" clicks through the intro and each reveal.
async function calling(p, n, mode = "skip", name) {
  const d = p.getByRole("dialog", { name: "The Calling" });
  await d.waitFor({ timeout: 15_000 });
  if (mode === "play") {
    await d.locator(".c-intro").click();
    for (let i = 1; i <= n; i++) {
      await d.locator(`.c-stage[data-reveal="${i}"]`).waitFor({ timeout: 10_000 });
      if (name && i === n) await p.screenshot({ path: `${SHOTS}/${name}-reveal.png` });
      await d.locator(".c-next").click();
    }
  } else await d.getByRole("button", { name: "Skip" }).click();
  await d.locator("[data-summary] .c-cell").nth(n - 1).waitFor({ timeout: 10_000 });
  if (await d.locator(".c-cell").count() !== n) throw new Error(`Calling summary shows ${await d.locator(".c-cell").count()} cards, expected ${n}`);
  await p.waitForTimeout(900);
  if (name) await p.screenshot({ path: `${SHOTS}/${name}-summary.png` });
  return d;
}
async function act(p, button, label, after) {
  await button.click();
  await p.locator(".status").filter({ hasText: new RegExp(`${label}(: done| failed)`) }).waitFor({ timeout: 90_000 }).catch(async (err) => { await p.screenshot({ path: `${SHOTS}/FAIL-${label.replace(/\W+/g, "-")}.png` }); throw err; });
  const text = await p.locator(".status").innerText();
  if (text.includes("failed")) throw new Error(`${label}: ${text}`);
  passed.push(label);
  await after?.();
  await p.getByRole("button", { name: "Dismiss" }).last().click().catch(() => {});
  await p.waitForTimeout(800);
}
const shot = (p, n) => p.screenshot({ path: `${SHOTS}/${n}.png`, fullPage: true });
// Collection panels: 0 Ascension, 1 Your heroes, 2 Marketplace.
const hero = (p, id, panel = 1) => p.locator(".mk .gx-panel").nth(panel).locator(`.tcg[data-hero="${id}"]`).first();
const expectCount = async (loc, n, what) => { await loc.first().waitFor({ timeout: 20_000 }); const got = await loc.count(); if (got !== n) throw new Error(`${what}: expected ${n}, got ${got}`); passed.push(what); };

const a = await open("demo", "demo"), b = await open("rival", "rival");
// FAST=1 skips the long early journey (summon, market, PvP, PvE) to iterate on the arena sections on a fresh stack.
const FAST = !!process.env.FAST;
if (!FAST) {

await tab(a, "Summon");
await expectCount(a.locator(".sm-row"), 16, "Summon deck lists 16 heroes");
await a.locator('[data-meter="5★"]').getByText("58 / 90").waitFor();
await a.locator('[data-guaranteed="true"]').waitFor();
passed.push("Summon shows demo pity 58/90 and the 50/50 guarantee");
await shot(a, "01-summon");

await tab(a, "Collection");
await expectCount(a.locator(".mk .gx-panel").nth(1).locator(".tcg"), 9, "Collection shows 6 owned heroes and 3 loaners");
await hero(a, 101).getByText("Burn 40% (3 turns)").first().waitFor();
await expectCount(a.locator(".tcg-tag.loan"), 3, "Collection badges the three loaners");
await a.locator(".tcg .elem-ico").first().waitFor();
await a.locator("[data-ascension] .asc-row").first().waitFor();
await shot(a, "02-collection");

await tab(a, "Wallet");
await act(a, a.getByRole("button", { name: /^Buy 50 MONO$/ }), "Buy 50 MONO");
await a.getByText("150.00").first().waitFor({ timeout: 15_000 });
await shot(a, "03-wallet");
await act(a, a.getByRole("button", { name: /^Get 50 test USDC$/ }), "Get 50 test USDC");
await a.getByRole("row", { name: /^USDC/ }).getByText("1035.00").waitFor({ timeout: 15_000 });
await a.getByRole("button", { name: /Test USDC again in \d+s/ }).waitFor();
passed.push("Faucet minted 50 test USDC (985 to 1035) and then holds for 60 s");

// Summon x1 reveals from the SlotHashes target slot on a plain local validator.
await tab(a, "Summon");
await act(a, a.getByRole("button", { name: /^Summon ×1 for 10 MONO/ }), "Summon ×1", async () => {
  // Play the whole Calling once: speed up the intro, take the reveal, land on the summary.
  const d = await calling(a, 1, "play", "03b-summoned");
  await d.getByRole("button", { name: "Close" }).click();
});
await a.getByRole("dialog", { name: "The Calling" }).waitFor({ state: "detached" });
await a.locator("[data-history]").getByText("Read from chain").waitFor();
await expectCount(a.locator("[data-hist-row]"), 1, "Summon history lists the first summon");
await shot(a, "03b2-history");
await tab(a, "Wallet");
await a.getByText("140.00").first().waitFor({ timeout: 15_000 });
passed.push("Summon ×1 revealed a hero and burned 10 MONO");

// Stardust: claim the monthly missions, then pay a main-banner summon with it; the MONO balance stays put.
await tab(a, "Summon");
await act(a, a.getByRole("button", { name: "Claim missions" }), "Claim missions");
await a.locator('[data-stardust="200"]').waitFor({ timeout: 15_000 });
passed.push("Claim missions granted 200 Stardust");
await act(a, a.getByRole("button", { name: /^Summon ×1 for 10 Stardust/ }), "Summon ×1 with Stardust", async () => {
  const d = await calling(a, 1, "skip", "03c-stardust-summon");
  await d.locator(".tcg-tag", { hasText: "Soulbound" }).first().waitFor({ timeout: 15_000 });
  passed.push("The Stardust summon's hero is tagged Soulbound");
  await d.getByRole("button", { name: "Close" }).click();
});
await a.locator('[data-stardust="190"]').waitFor({ timeout: 15_000 });
await a.getByRole("button", { name: "Missions claimed this month" }).waitFor();
if ((await a.locator(".balances .bal").first().innerText()).includes("140.00")) passed.push("Stardust summon spent 10 Stardust and no MONO");
else throw new Error(`Stardust summon changed MONO: ${await a.locator(".balances .bal").first().innerText()}`);
await shot(a, "03d-stardust");
await tab(a, "Collection");
await a.getByText("Soulbound · not tradable").first().waitFor({ timeout: 15_000 });
await shot(a, "03g-soulbound");
passed.push("A soulbound hero shows not tradable in place of List");
await tab(a, "Summon");

// Premium banner: its own deck and pity, 12 MONO a summon, MONO only.
await a.getByRole("button", { name: "Premium banner" }).click();
await a.locator('[data-meter="5★"]').getByText("0 / 70").waitFor();
if (await a.getByRole("button", { name: /Stardust/ }).filter({ hasText: "×1" }).count()) throw new Error("premium banner offers a Stardust summon");
await act(a, a.getByRole("button", { name: /^Summon ×1 for 12 MONO/ }), "Summon ×1", async () => {
  const d = await calling(a, 1, "skip", "03e-premium-summon");
  await d.getByRole("button", { name: "Close" }).click();
});
await a.locator('[data-meter="5★"]').getByText("1 / 70").waitFor({ timeout: 15_000 });
await a.locator(".balances").getByText("128.00").waitFor({ timeout: 15_000 });
passed.push("Premium banner summon burned 12 MONO and moved its own pity to 1/70");
await shot(a, "03f-premium");
await a.getByRole("button", { name: "Main banner" }).click();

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
const listing = hero(b, 103, 2);
await listing.waitFor({ timeout: 15_000 });
await shot(b, "05-marketplace");
const vaultBefore = await tokens(VAULT);
await act(b, listing.getByRole("button", { name: "Buy" }), "Buy");
await hero(b, 103, 1).waitFor({ timeout: 15_000 });
const fee = Math.round((await tokens(VAULT) - vaultBefore) * 1e6) / 1e6;
if (fee !== 0.25) throw new Error(`season vault took ${fee} MONO of the 5 MONO sale, expected 0.25`);
passed.push("Marketplace fee (5% of 5 MONO) landed in the season vault");
await shot(b, "06-bought");

// PvP: demo's Seravine challenges, rival's Korrath accepts, both play the best legal move until the battle closes.
const pick = async (p, id) => {
  const box = p.locator(".ar-fighterbox:not([open]) > summary");
  if (await box.count()) await box.first().click();
  await p.locator(`.ar-pick[data-hero="${id}"]`).first().click();
};
await tab(a, "Arena"); await tab(b, "Arena");
await pick(a, 101);
const stake = await a.getByLabel("Wager in MONO").inputValue();
if (stake !== "10") throw new Error(`default duel table is ${stake}`);
await act(a, a.getByRole("button", { name: /^Challenge with/ }), "Create challenge");
passed.push("Duel staked at the 10 MONO table");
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
const slime = a.locator('.ar-enemy[data-enemy="1"]');
await slime.getByText("Win pays ✧ 6 Stardust").waitFor();
const dustBefore = Number(await a.locator("[data-pve-left]").getAttribute("data-pve-left"));
const monoBeforePve = await a.locator(".balances .bal").first().innerText();
await act(a, slime.getByRole("button", { name: "Fight" }), "Fight Slime");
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
const pveText = (await a.locator(".ar-result").innerText()).replace(/\s+/g, " ").replace(/ Dismiss$/i, "");
passed.push(`PvE settled after ${rounds} rounds: ${pveText}`);
await shot(a, "13-pve-result");
if (/Victory/.test(pveText)) {
  if (!/6 Stardust/.test(pveText)) throw new Error(`PvE win paid: ${pveText}`);
  await a.locator(`[data-pve-left="${dustBefore - 6}"]`).waitFor({ timeout: 15_000 });
  passed.push("PvE win paid 6 Stardust against the monthly cap");
}
if ((await a.locator(".balances .bal").first().innerText()) !== monoBeforePve) throw new Error("PvE moved MONO");
passed.push("PvE was unstaked: no MONO moved");

}

// ---------- ascension: a 10-summon makes duplicates, then one is burned into its twin ----------
await tab(a, "Summon");
await act(a, a.getByRole("button", { name: /^Summon ×10 for 100 MONO/ }), "Summon ×10", async () => {
  const d = await calling(a, 10, "skip", "14-summon-x10");
  await d.locator("[data-pity]").waitFor();
  await d.getByRole("button", { name: "Close" }).click();
});
await shot(a, "14b-history-x10");
passed.push("Summon ×10 revealed ten heroes");
await tab(a, "Collection");
const asc = a.locator("[data-asc-hero]").filter({ has: a.locator("button:not([disabled])", { hasText: "Ascend to C1" }) }).first();
await asc.waitFor({ timeout: 20_000 });
const ascHero = await asc.getAttribute("data-asc-hero");
const copiesBefore = await a.locator(`.tcg[data-hero="${ascHero}"]`).count();
await shot(a, "15-ascension-before");
await act(a, asc.getByRole("button", { name: "Ascend to C1" }), "Ascend \\w+");
await a.locator(`[data-asc-hero="${ascHero}"][data-level="1"]`).waitFor({ timeout: 20_000 });
await a.locator(`.tcg[data-hero="${ascHero}"] .tcg-tag.con`).first().waitFor({ timeout: 20_000 });
await expectCount(a.locator(`.tcg[data-hero="${ascHero}"]`), copiesBefore - 1, "Ascension burned the duplicate");
passed.push(`Ascension raised hero ${ascHero} to C1`);
await shot(a, "16-ascension-after");

// Fuse: a remaining duplicate is burned for shards.
const fusable = a.locator("[data-asc-hero]").filter({ has: a.locator("button:not([disabled])", { hasText: /^Fuse for/ }) }).first();
await fusable.waitFor({ timeout: 20_000 });
const fuseHero = await fusable.getAttribute("data-asc-hero");
const fuseCopies = await a.locator(`.tcg[data-hero="${fuseHero}"]`).count();
const fuseLabel = await fusable.getByRole("button", { name: /^Fuse for/ }).innerText();
await act(a, fusable.getByRole("button", { name: /^Fuse for/ }), "Fuse \\w+");
const gained = Number(fuseLabel.match(/\d+/)[0]);
await a.locator(`[data-shards="${gained}"]`).waitFor({ timeout: 20_000 });
await expectCount(a.locator(`.tcg[data-hero="${fuseHero}"]`), fuseCopies - 1, "Fuse burned the duplicate");
passed.push(`Fuse turned a copy of hero ${fuseHero} into ${gained} shards`);
await shot(a, "16b-fused");

// ---------- 3v3 matches ----------
const rivalKey = Keypair.fromSecretKey(Uint8Array.from(JSON.parse(readFileSync(new globalThis.URL("../public/demo-player.json", import.meta.url), "utf8")).rival)).publicKey.toBase58();
// Deselects before it selects: the bring holds at most 6, and a big collection's default bring is already full.
const setBring = async (p, wanted) => {
  const seen = new Set();
  const plan = [];
  for (const box of await p.locator(".mt-bringbox:not([open]) > summary").all()) await box.click();
  for (const tile of await p.locator(".mt-bring .mt-tile").all()) {
    const key = `${await tile.getAttribute("data-hero")}:${await tile.getAttribute("data-loaner")}`;
    const want = wanted.includes(key) && !seen.has(key);
    if (want) seen.add(key);
    plan.push([tile, want]);
  }
  for (const pass of [false, true]) {
    for (const [tile, want] of plan) if (want === pass && ((await tile.getAttribute("aria-pressed")) === "true") !== want) await tile.click();
  }
};

// The Reveal that follows a second Lock in replaces its status line within milliseconds, so wait on any sign it went through.
async function lockClick(p) {
  await p.getByRole("button", { name: "Lock in", exact: true }).click();
  await p.waitForFunction(() => {
    const t = document.querySelector(".status")?.textContent ?? "";
    if (/Lock in failed/.test(t)) throw new Error(t);
    return /Lock in: done|Reveal/.test(t) || /Locked in/.test(document.body.innerText) || !!document.querySelector(".stage.m3");
  }, null, { timeout: 60_000 });
}

async function pickTeams(p, manual, { picks = [101, 201, 301], reserve = 305, ban = null } = {}) {
  await p.locator('[data-phase="pick"]').waitFor({ timeout: 60_000 });
  if (manual) {
    for (const id of picks) await p.locator(`.mt-card[data-hero="${id}"]`).getByRole("button", { name: "Pick", exact: true }).click();
    if (reserve) await p.locator(`.mt-card[data-hero="${reserve}"]`).getByRole("button", { name: "Reserve" }).click();
    await p.locator(ban ? `.mt-tile.foe[data-ban="${ban}"]` : ".mt-tile.foe").first().click();
    await shot(p, manual);
  } else await p.getByRole("button", { name: "Suggest team" }).click();
  await lockClick(p);
}

let sawEffect = false, sawFaint = false, sawReplace = false, mrounds = 0;
async function playSide(p, who, tag) {
  for (let i = 0; i < 600; i++) {
    const stage = p.locator(".stage.m3");
    if (await stage.count()) {
      const phase = await stage.getAttribute("data-phase");
      if (phase === "finished") return;
      if (!sawEffect && who === "demo" && (await p.locator(".combatlog .se").count())) { sawEffect = true; await shot(p, `${tag}-callout`); }
      if (!sawFaint && who === "demo" && (await p.locator(".combatlog .dmg", { hasText: "faints!" }).count())) { sawFaint = true; await shot(p, `${tag}-faint`); }
      const send = p.getByRole("button", { name: "Send in", exact: true });
      const lock = p.getByRole("button", { name: "Lock in", exact: true });
      const benchOn = stage.locator(".bench.me .bench-tile:not([disabled])");
      if ((await send.count()) && (await benchOn.count())) {
        const first = !sawReplace;
        if (first) { sawReplace = true; await shot(p, `${tag}-replace-${who}`); }
        await benchOn.first().click(); await send.click();
        await p.locator(".status").filter({ hasText: /Send in(: done| failed)/ }).waitFor({ timeout: 60_000 }).catch(() => {});
        if (first) await shot(p, `${tag}-sent-in-${who}`);
      } else if (await lock.count()) {
        const move = ["Burst", "Skill", "Basic"].map((m) => stage.locator(`.slot[data-move="${m}"]:not([disabled])`));
        let chose = false;
        for (const btn of move) if (await btn.count()) { await btn.click(); chose = true; break; }
        if (!chose && (await benchOn.count())) await benchOn.first().click();
        if (await lock.isEnabled()) {
          await lockClick(p);
          if (who === "demo") { mrounds++; if (mrounds === 3) await shot(p, `${tag}-mid`); }
        }
      }
      if (await p.locator(".status.err").count()) throw new Error(`${who}: ${await p.locator(".status.err").innerText()}`);
    }
    await p.waitForTimeout(700);
  }
  throw new Error(`${who} never reached the end of the match`);
}
const playMatch = async (tag) => {
  await Promise.all([a, b].map((p) => p.locator(".stage.m3").waitFor({ timeout: 90_000 })));
  await shot(a, `${tag}-stage-demo`); await shot(b, `${tag}-stage-rival`);
  await Promise.all([playSide(a, "demo", tag), playSide(b, "rival", tag)]);
  for (const p of [a, b]) await p.getByRole("button", { name: /Close match|Settle ratings/ }).waitFor({ timeout: 20_000 });
  await shot(a, `${tag}-finished-demo`); await shot(b, `${tag}-finished-rival`);
};

// The 10-summon above spends all of a fresh stack's 100 MONO; the full journey bought 50 earlier.
if (FAST) { await tab(a, "Wallet"); await act(a, a.getByRole("button", { name: /^Buy 50 MONO$/ }), "Buy 50 MONO"); }
await a.reload(); await b.reload();
await tab(a, "Match"); await tab(b, "Match");
await a.locator(".mt-bringbox > summary").first().waitFor({ timeout: 20_000 });
// Lopsided on purpose so a hero faints and the rival must Send in a replacement: demo fields its 5★ and 4★ strikers,
// the rival brings only its three 3★ loaners (a bring of 3, so demo's ban changes nothing) and bans the 302 demo left out.
await setBring(a, ["101:false", "201:false", "301:false", "305:false", "302:true"]);
await a.getByLabel("Opponent address").fill(rivalKey);
await a.getByLabel("Stake in MONO").selectOption("10");
const demoKey = Keypair.fromSecretKey(Uint8Array.from(JSON.parse(readFileSync(new globalThis.URL("../public/demo-player.json", import.meta.url), "utf8")).demo)).publicKey;
const rivalPk = new PublicKey(rivalKey);
const staked0 = [await monoOf(demoKey), await monoOf(rivalPk), await tokens(VAULT)];
await act(a, a.getByRole("button", { name: "Create match" }), "Create match");
await b.locator('[data-invite] [data-stake="10"]').waitFor({ timeout: 20_000 });
await shot(b, "16-invite");
await b.locator(".mt-bringbox > summary").first().waitFor({ timeout: 20_000 });
await setBring(b, ["301:true", "302:true", "305:true"]);
await act(b, b.getByRole("button", { name: "Join with my bring" }), "Join match");
await Promise.all([pickTeams(a, "17-pick-demo"), pickTeams(b, "17-pick-rival", { picks: [301, 302, 305], reserve: null, ban: 302 })]);
passed.push("3v3 match: bring 5, pick 3 with a reserve and a ban, locked in blind");
await playMatch("18-direct");
passed.push(`Direct 3v3 played to the end in ${mrounds} demo mrounds (callout seen: ${sawEffect}, faint seen: ${sawFaint}, replacement seen: ${sawReplace})`);
if (!sawFaint || !sawReplace) throw new Error(`direct 3v3: faint seen ${sawFaint}, replacement seen ${sawReplace}`);
await act(a, a.getByRole("button", { name: "Close match" }), "Close match");
await b.locator(".stage.m3").waitFor({ state: "detached", timeout: 20_000 });
await a.locator('[data-outcome]').waitFor({ timeout: 20_000 });
passed.push(`Direct result: ${(await a.locator("[data-outcome]").innerText()).split("\n")[0]}`);
{
  const [d, r, v] = [await monoOf(demoKey) - staked0[0], await monoOf(rivalPk) - staked0[1], await tokens(VAULT) - staked0[2]];
  const round = (x) => Math.round(x * 1e6) / 1e6;
  // The lopsided teams make this a demo win, never a turn-cap decision or a draw.
  if (round(d) !== 8.4 || round(r) !== -10 || round(v) !== 0.64) throw new Error(`10 MONO table settled demo ${d}, rival ${r}, vault ${v}`);
  passed.push(`Staked 3v3 at 10 MONO settled on-chain: demo ${round(d)}, rival ${round(r)}, season vault +${round(v)} (8% rake, 40% kept)`);
}
await shot(a, "19-direct-result");
await a.getByRole("button", { name: "Dismiss" }).first().click();

// ---------- ranked ----------
await tab(a, "Ranked"); await tab(b, "Ranked");
for (const p of [a, b]) await act(p, p.getByRole("button", { name: "Create ranked profile" }), "Create profile");
for (const p of [a, b]) await p.locator("[data-rating]").getByText("1000").waitFor({ timeout: 20_000 });
await shot(a, "20-ranked-new");
await act(a, a.getByRole("button", { name: /^Join ranked queue/ }), "Join queue");
await a.locator("[data-queued]").waitFor({ timeout: 20_000 });
await shot(a, "21-queued");
await b.waitForTimeout(8_000);
await act(b, b.getByRole("button", { name: /^Join ranked queue/ }), "Join queue");
for (const p of [a, b]) await p.getByText("Your ranked match is live").waitFor({ timeout: 20_000 });
passed.push("Ranked: second player joining the queue paired on the spot");
for (const p of [a, b]) await tab(p, "Match");
mrounds = 0; sawEffect = false; sawFaint = false; sawReplace = false;
await Promise.all([pickTeams(a, null), pickTeams(b, null)]);
await playMatch("22-ranked");
await act(a, a.getByRole("button", { name: "Settle ratings" }), "Settle ratings");
const banner = await a.locator("[data-outcome]").innerText();
passed.push(`Ranked result: ${banner.split("\n")[0]}`);
await shot(a, "23-ranked-result");
await tab(a, "Ranked"); await tab(b, "Ranked");
const rating = async (p) => Number(await p.locator("[data-rating]").innerText());
await b.waitForFunction(() => document.querySelector("[data-rating]")?.textContent !== "1000", null, { timeout: 20_000 }).catch(() => {});
const [ra, rb] = [await rating(a), await rating(b)];
if (ra + rb !== 2000) throw new Error(`ratings are not zero-sum: ${ra} + ${rb}`);
if (/Victory|Defeat/.test(banner) && ra === 1000) throw new Error("a decided match left the winner's rating unchanged");
passed.push(`Ratings after the match: demo ${ra}, rival ${rb}`);
await a.locator('[data-ladder] tr[data-you="true"]').waitFor({ timeout: 20_000 });
await shot(a, "24-ladder-demo"); await shot(b, "25-ladder-rival");

// ---------- usernames ----------
await tab(a, "Wallet"); await tab(b, "Wallet");
await a.getByLabel("Name", { exact: true }).fill("Admin");
await a.locator('[data-name-status="bad"]').getByText("Reserved").waitFor();
await a.getByLabel("Name", { exact: true }).fill("DemoHero");
await a.locator('[data-name-status="available"]').waitFor({ timeout: 15_000 });
await shot(a, "24b-name-available");
await act(a, a.getByRole("button", { name: "Claim name" }), "Claim name");
await a.locator("[data-my-name]").getByText("DemoHero").waitFor({ timeout: 20_000 });
if (!(await conn.getAccountInfo(pda("username", "demohero")))) throw new Error("the username PDA was not created");
passed.push("Username: demo claimed DemoHero; the lowercase PDA exists on-chain");
await shot(a, "24c-name-claimed");
await b.getByLabel("Name", { exact: true }).fill("demohero");
await b.locator('[data-name-status="taken"]').waitFor({ timeout: 15_000 });
passed.push("Username: rival sees demohero as taken (case-insensitive)");
await tab(a, "Ranked"); await tab(b, "Ranked");
await a.locator('[data-ladder] tr[data-you="true"]').getByText("DemoHero (you)").waitFor({ timeout: 20_000 });
await b.locator('[data-ladder] tr[data-you="false"]').getByText("DemoHero").waitFor({ timeout: 20_000 });
passed.push("Username: the ladder shows DemoHero instead of demo's address, for both players");
await shot(a, "24d-ladder-name-demo"); await shot(b, "24e-ladder-name-rival");

// ---------- timeout claim: rival joins a match and never answers ----------
await a.getByRole("button", { name: "Dismiss" }).first().click().catch(() => {});
await tab(a, "Match"); await tab(b, "Match");
await a.locator(".mt-bringbox > summary").first().waitFor({ timeout: 20_000 });
await a.getByLabel("Opponent address").fill(rivalKey);
if ((await a.getByLabel("Stake in MONO").inputValue()) !== "0") throw new Error("a new match does not default to a friendly");
const friendly0 = [await monoOf(demoKey), await monoOf(rivalPk)];
await act(a, a.getByRole("button", { name: "Create match" }), "Create match");
await b.locator('[data-invite] [data-stake="0"]').waitFor({ timeout: 20_000 });
await act(b, b.getByRole("button", { name: "Join with my bring" }), "Join match");
await pickTeams(a, null);
await a.locator("[data-match-phase]").getByText("Team selection").waitFor();
await shot(a, "26-waiting-on-rival");
await a.getByRole("button", { name: "Claim timeout" }).waitFor({ timeout: 480_000 });
await shot(a, "27-claim-timeout");
await act(a, a.getByRole("button", { name: "Claim timeout" }), "Claim timeout");
await a.getByText("Victory by timeout").waitFor({ timeout: 20_000 });
await act(a, a.getByRole("button", { name: "Close match" }), "Close match");
await a.locator('[data-outcome="win"]').waitFor({ timeout: 20_000 });
passed.push("Timeout claim: the silent rival forfeited team selection and the match closed");
if (await monoOf(demoKey) !== friendly0[0] || await monoOf(rivalPk) !== friendly0[1]) throw new Error("the friendly moved MONO");
passed.push("The friendly (stake 0) moved no MONO for either player");
await shot(a, "28-timeout-won");

// ---------- cosmetics shop ----------
await tab(a, "Wallet");
await act(a, a.getByRole("button", { name: /^Buy 50 MONO$/ }), "Buy 50 MONO");
// The earlier steps leave ~31 MONO; the frame (60) plus the title (25) need 85, so top up twice.
await act(a, a.getByRole("button", { name: /^Buy 50 MONO$/ }), "Buy 50 MONO");
await tab(a, "Shop");
await expectCount(a.locator("[data-cosmetic]"), 3, "Shop lists the three seeded cosmetics");
await a.locator('[data-cosmetic="3"] .cs-why').waitFor();
passed.push("Shop: the shards-only Ashen Halo is disabled with a reason while short");
await shot(a, "29-shop-before");
const wardrobeHas = async (id) => { const info = await conn.getAccountInfo(pda("cosmetics", demoKey.toBuffer())); return !!info && (info.data[8 + (id >> 3)] & (1 << (id & 7))) !== 0; };
const mono0 = await monoOf(demoKey);
await act(a, a.locator('[data-cosmetic="1"] [data-buy="mono"]'), "Buy Gilded Frame");
await a.locator('[data-cosmetic="1"][data-owned="true"]').waitFor({ timeout: 20_000 });
if (!(await wardrobeHas(1))) throw new Error("the wardrobe bit for Gilded Frame is not set");
if (Math.round((mono0 - await monoOf(demoKey)) * 1e6) / 1e6 !== 60) throw new Error("Gilded Frame did not burn 60 MONO");
passed.push("Shop: Gilded Frame bought with 60 MONO (burned, wardrobe bit set on chain)");
const shards = Number(await a.locator("[data-shards]").first().getAttribute("data-shards"));
{
  // Shards pay 100 for the title; a journey that fused only a 3-star copy has too few, so MONO pays 25 instead.
  const how = shards >= 100 ? "shards" : "mono";
  await act(a, a.locator(`[data-cosmetic="2"] [data-buy="${how}"]`), "Buy Bellwright's Title");
  await a.locator('[data-cosmetic="2"][data-owned="true"]').waitFor({ timeout: 20_000 });
  if (!(await wardrobeHas(2))) throw new Error("the wardrobe bit for Bellwright's Title is not set");
  await a.locator('[data-cosmetic="2"]').getByRole("button", { name: "Equip" }).click();
  passed.push(`Shop: Bellwright's Title bought with ${how} (${shards} shards held)`);
}
await a.locator('[data-cosmetic="1"]').getByRole("button", { name: "Equip" }).click();
await a.locator('[data-cosmetic="1"][data-equipped="true"]').waitFor();
await shot(a, "30-shop-after");
await a.locator(".wl-chip [data-title]").getByText("Bellwright").waitFor();
await tab(a, "Collection");
await a.locator('.mk .gx-panel .tcg[data-frame="1"]').first().waitFor({ timeout: 20_000 });
await a.locator('.tcg[data-frame="1"] a[data-verify]').first().waitFor();
const href = await a.locator("a[data-verify]").first().getAttribute("href");
if (!/^https:\/\/explorer\.solana\.com\/address\/[1-9A-HJ-NP-Za-km-z]{32,44}\?cluster=custom&customUrl=/.test(href)) throw new Error(`bad explorer link ${href}`);
passed.push("Collection: equipped frame shows on owned cards, each with a well-formed Verify on-chain link");
await shot(a, "31-framed-collection");
await tab(a, "Ranked");
await a.locator('[data-ladder] tr[data-you="true"] [data-title]').waitFor({ timeout: 20_000 });
await shot(a, "32-ladder-title");

// ---------- verify page ----------
await tab(a, "Wallet");
await act(a, a.getByRole("button", { name: /^Buy 50 MONO$/ }), "Buy 50 MONO");
await tab(a, "Summon");
// Two summons, so the checked reveal has a previous reveal on its pity account to prove the pity it started from.
for (let i = 0; i < 2; i++) await act(a, a.getByRole("button", { name: /^Summon ×1 for 10 MONO/ }), "Summon ×1", async () => {
  const d = await calling(a, 1, "skip");
  await d.getByRole("button", { name: "Close" }).click();
});
await a.locator("[data-hist-row] a[data-verify-tx]").first().click();
await a.locator('[data-fair="match"]').waitFor({ timeout: 60_000 });
await a.locator('[data-ix="reveal"]').waitFor();
await a.locator("[data-event]").getByText(/^Revealed 1 hero: /).waitFor();
passed.push("Verify: a fresh reveal decodes and its draw is recomputed from the slot hash and matches");
await shot(a, "33-verify-reveal");
await tab(a, "Collection");
await a.locator("a[data-verify-app]").first().click();
await a.locator("[data-hero-account] [data-check=true]").nth(1).waitFor({ timeout: 30_000 });
await a.locator("[data-hero-account]").getByText("that's you").waitFor();
passed.push("Verify: a card's Verify on-chain opens its hero account with owner and discriminator checks");
await shot(a, "34-verify-hero");
await a.locator(".wl-chip").click();
await a.getByRole("menuitem", { name: "Verify my wallet" }).click();
await a.locator("[data-wallet]").getByText("yes, it has a player record").waitFor({ timeout: 30_000 });
await a.locator("[data-recent]").first().waitFor({ timeout: 30_000 });
passed.push("Verify: the wallet menu opens a wallet summary with recent transactions");
await shot(a, "35-verify-wallet");

console.log("passed:", passed.join(", "));
if (errors.length) { console.log("errors:\n" + errors.join("\n")); process.exitCode = 1; }
await browser.close();
