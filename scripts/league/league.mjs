// A ranked league of AI bots on a local validator: register, summon, queue, play 3v3 commit-reveal
// matches, then check the ratings and write a JSON report.
//   node scripts/league/league.mjs --rpc http://127.0.0.1:8930 --bots 20 --games 12 [--minutes 25]
//     [--idle 0.08] [--concurrency 32] [--seed 1] [--out report.json]
// Expects scripts/localnet/seed-v4.mjs to have run against the same RPC (scripts/league/run.sh does both).
import { spawn } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { parseArgs } from "node:util";
import { KEYS, PDA, ROSTER, SUPPLY, MAIN_ODDS, SEASON, SLOT_HASHES, idl, anchor, web3, spl, BN, keypair, ROOT } from "../localnet/v4.mjs";

const { values: arg } = parseArgs({
  options: {
    rpc: { type: "string", default: "http://127.0.0.1:8930" }, bots: { type: "string", default: "20" }, games: { type: "string", default: "12" },
    minutes: { type: "string", default: "25" }, idle: { type: "string", default: "0.08" }, concurrency: { type: "string", default: "32" },
    seed: { type: "string", default: "1" }, out: { type: "string" },
  },
});
const N = Number(arg.bots), GAMES = Number(arg.games), IDLE = Number(arg.idle), DEADLINE = Date.now() + Number(arg.minutes) * 60_000;
const conn = new web3.Connection(arg.rpc, { commitment: "confirmed", disableRetryOnRateLimit: true });
const admin = keypair(path.join(KEYS, "admin.json"));
const program = new anchor.Program(idl, new anchor.AnchorProvider(conn, new anchor.Wallet(admin), { commitment: "confirmed" }));
const coder = new anchor.BorshAccountsCoder(idl);
const events = new anchor.BorshEventCoder(idl);
const m = program.methods;
const PID = program.programId;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const log = (...a) => console.log(`[league ${((Date.now() - T0) / 1000).toFixed(0)}s]`, ...a);
const T0 = Date.now();
const LEAGUE_BANNER = 3;
const POLICIES = ["random", "greedy", "smart"];

// Seeded PRNG for every choice the league makes (rosters, idling), so a run can be repeated.
let rs = BigInt(arg.seed) * 0x9e3779b97f4a7c15n;
const rand = () => { rs = (rs + 0x9e3779b97f4a7c15n) & 0xffffffffffffffffn; let z = rs; z = ((z ^ (z >> 30n)) * 0xbf58476d1ce4e5b9n) & 0xffffffffffffffffn; z = ((z ^ (z >> 27n)) * 0x94d049bb133111ebn) & 0xffffffffffffffffn; return Number((z ^ (z >> 31n)) >> 11n) / 2 ** 53; };

// ---------- metrics ----------
const failures = new Map(); // error name -> count
const cuByIx = new Map(); // ix label -> sampled CU values
const ratedBySig = new Map(); // rate_match signature -> its MatchRated events (one landing per signature)
const fail = (name) => failures.set(name, (failures.get(name) ?? 0) + 1);
function errorName(e) {
  const logs = e?.logs ?? e?.transactionLogs ?? [];
  const a = logs.map((l) => /Error Code: (\w+)\./.exec(l)).find(Boolean);
  if (a) return a[1];
  // A thrown non-Error (a raw RPC error object) printed as "[object Object]" in the v4-final run.
  const msg = e instanceof Error ? e.message : typeof e === "object" ? JSON.stringify(e) : String(e);
  const c = /custom program error: 0x([0-9a-f]+)/.exec(msg);
  if (c) return idl.errors.find((x) => x.code === parseInt(c[1], 16))?.name ?? `custom ${parseInt(c[1], 16)}`;
  const j = /"Custom":(\d+)/.exec(msg); // a landed transaction that failed: {"InstructionError":[i,{"Custom":n}]}
  if (j) return idl.errors.find((x) => x.code === Number(j[1]))?.name ?? `custom ${j[1]}`;
  if (/blockhash not found|Blockhash not found/.test(msg)) return "BlockhashNotFound";
  if (/already been processed/.test(msg)) return "AlreadyProcessed";
  if (/block height exceeded|expired/.test(msg)) return "TxExpired";
  return msg.split("\n")[0].slice(0, 60);
}

// Bounded concurrency over every RPC send.
let inflight = 0;
const waiters = [];
const LIMIT = Number(arg.concurrency);
async function slot_() { while (inflight >= LIMIT) await new Promise((r) => waiters.push(r)); inflight++; }
const release = () => { inflight--; waiters.shift()?.(); };

let blockhash = null;
async function refreshBlockhash() { blockhash = await conn.getLatestBlockhash("confirmed"); }

/** Sends one transaction and waits for it. Throws with the program error name in `.name2`. */
async function send(label, ixs, payer, signers = []) {
  await slot_();
  try {
    if (!blockhash) await refreshBlockhash();
    const tx = new web3.Transaction().add(web3.ComputeBudgetProgram.setComputeUnitLimit({ units: 1_000_000 }), ...ixs);
    tx.feePayer = payer.publicKey;
    tx.recentBlockhash = blockhash.blockhash;
    tx.sign(payer, ...signers.filter((s) => !s.publicKey.equals(payer.publicKey)));
    const sig = await conn.sendRawTransaction(tx.serialize(), { preflightCommitment: "confirmed" });
    const res = await conn.confirmTransaction({ signature: sig, ...blockhash }, "confirmed");
    if (res.value.err) throw Object.assign(new Error(JSON.stringify(res.value.err)), { logs: [] });
    // Read CU and events now: the test validator prunes old transactions, so a pass after the league misses them.
    const cus = cuByIx.get(label) ?? []; cuByIx.set(label, cus);
    if (cus.length < 25 || label === "rate_match") await inspect(sig, label, cus);
    return sig;
  } catch (e) {
    const name = errorName(e);
    fail(`${label}: ${name}`);
    throw Object.assign(e, { name2: name });
  } finally {
    release();
  }
}
const quiet = (p) => p.catch(() => null);
async function inspect(sig, label, cus) {
  let tx = null;
  for (let i = 0; i < 10 && !tx; i++) tx = await conn.getTransaction(sig, { commitment: "confirmed", maxSupportedTransactionVersion: 0 }).catch(() => null) ?? (await sleep(300), null);
  if (!tx) return fail(`${label}: tx not readable`);
  if (cus.length < 25 && tx.meta?.computeUnitsConsumed != null) cus.push(tx.meta.computeUnitsConsumed - 150); // minus the compute-budget ix
  if (label !== "rate_match" || ratedBySig.has(sig)) return;
  const evs = [];
  for (const l of tx.meta?.logMessages ?? []) {
    if (!l.startsWith("Program data: ")) continue;
    const ev = events.decode(l.slice("Program data: ".length));
    if (ev?.name === "MatchRated" || ev?.name === "matchRated") evs.push(camel(ev.data));
  }
  ratedBySig.set(sig, evs);
}

// ---------- the policy brains (scripts/league/policy, the program's own arena code on the host) ----------
const bin = path.join(ROOT, "target/release/league-policy");
class Brain {
  constructor() {
    this.p = spawn(bin, [], { stdio: ["pipe", "pipe", "inherit"] });
    this.buf = ""; this.q = [];
    this.p.stdout.on("data", (d) => { this.buf += d; let i; while ((i = this.buf.indexOf("\n")) >= 0) { const line = this.buf.slice(0, i); this.buf = this.buf.slice(i + 1); this.q.shift()(line); } });
  }
  ask(line) { return new Promise((r) => { this.q.push(r); this.p.stdin.write(line + "\n"); }); }
}
const brains = Array.from({ length: Math.max(2, Math.min(8, os.cpus().length - 2)) }, () => new Brain());
let rr = 0;
const ask = (line) => brains[rr++ % brains.length].ask(line);
const askAll = (line) => Promise.all(brains.map((b) => b.ask(line)));

// ---------- chain helpers ----------
const hex = (b) => Buffer.from(b).toString("hex");
const disc = (name) => Buffer.from(idl.instructions.find((i) => i.name === name).discriminator);
const raw = (name, keys, data = Buffer.alloc(0)) => new web3.TransactionInstruction({ programId: PID, keys, data: Buffer.concat([disc(name), data]) });
const w = (pubkey) => ({ pubkey, isWritable: true, isSigner: false });
const r = (pubkey) => ({ pubkey, isWritable: false, isSigner: false });
const signer = (pubkey) => ({ pubkey, isWritable: false, isSigner: true });
const camel = (v) => Array.isArray(v) ? v.map(camel) : v && Object.getPrototypeOf(v) === Object.prototype
  ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k.replace(/_([a-z0-9])/g, (_, c) => c.toUpperCase()), camel(x)])) : v;
/** Account decode with camelCase keys, as `program.account.*.fetch` returns. */
const decode = (name, data) => camel(coder.decode(name, data));
const variant = (e) => { const k = Object.keys(e)[0]; return k[0].toLowerCase() + k.slice(1); }; // coder gives PascalCase variants
const mono = (kp) => spl.getAssociatedTokenAddressSync(PDA.monoMint, kp.publicKey);
let SLOT = 0;
(async function pollSlot() { for (;;) { try { SLOT = await conn.getSlot("confirmed"); } catch {} await sleep(200); } })();
(async function pollHash() { for (;;) { try { await refreshBlockhash(); } catch {} await sleep(1500); } })();

const FREE_SLOTS = 25, REVEAL_SLOTS = 75, EXPIRE_SLOTS = 1500;
const bucketOf = (rating) => Math.min(Math.max(Math.floor((rating - 800) / 100), 0), 5);

// ---------- setup ----------
async function setup() {
  await conn.confirmTransaction(await conn.requestAirdrop(admin.publicKey, 1_000 * web3.LAMPORTS_PER_SOL), "confirmed");
  const cfg = await program.account.config.fetch(PDA.config);
  if (!cfg.loaners) throw new Error("run scripts/localnet/seed-v4.mjs first");
  if (!(await conn.getAccountInfo(PDA.banner(LEAGUE_BANNER)))) {
    const now = Math.floor(Date.now() / 1000);
    const input = { price: new BN(10_000_000), startTs: new BN(now - 86_400), endTs: new BN(now + 365 * 86_400), featured: null, slots: ROSTER.map((h) => ({ heroId: h.id, supply: SUPPLY[h.id] * 8 })), odds: MAIN_ODDS, acceptsSoft: false };
    await m.createBanner(new BN(LEAGUE_BANNER), input).accountsStrict({ admin: admin.publicKey, config: PDA.config, banner: PDA.banner(LEAGUE_BANNER), systemProgram: web3.SystemProgram.programId })
      .remainingAccounts(ROSTER.map((h) => w(PDA.hero(h.id)))).rpc();
  }
  const heroes = await conn.getMultipleAccountsInfo(ROSTER.map((h) => PDA.hero(h.id)));
  await askAll(`heroes ${heroes.map((a) => hex(a.data)).join(" ")}`);
  return cfg;
}

const HERO = Object.fromEntries(ROSTER.map((h) => [h.id, h]));

class Bot {
  constructor(i) {
    this.i = i; this.kp = web3.Keypair.generate(); this.pk = this.kp.publicKey;
    this.policy = POLICIES[i % 3];
    // Spend: 1, 2 or 4 ten-pulls, drawn independently of policy so rosters don't track skill.
    this.tenPulls = [1, 1, 2, 4][Math.floor(rand() * 4)];
    this.games = 0; this.done = false;
  }
  async fund(cfg) {
    const usdcAta = spl.getAssociatedTokenAddressSync(cfg.usdcMint, this.pk);
    const usdc = this.tenPulls * 100 * 100_000; // MONO price 0.1 USDC, 100 MONO per ten-pull, no starter grant
    const ixs = [
      web3.SystemProgram.transfer({ fromPubkey: admin.publicKey, toPubkey: this.pk, lamports: 3 * web3.LAMPORTS_PER_SOL }),
      spl.createAssociatedTokenAccountIdempotentInstruction(admin.publicKey, usdcAta, this.pk, cfg.usdcMint),
    ];
    if (usdc) ixs.push(spl.createMintToInstruction(cfg.usdcMint, usdcAta, admin.publicKey, usdc));
    await send("fund", ixs, admin);
    await send("register", [await m.register().accountsStrict({ player: this.pk, config: PDA.config, playerRecord: PDA.player(this.pk), monoMint: PDA.monoMint, playerMono: mono(this.kp), tokenProgram: spl.TOKEN_PROGRAM_ID, associatedTokenProgram: spl.ASSOCIATED_TOKEN_PROGRAM_ID, systemProgram: web3.SystemProgram.programId })
      .remainingAccounts([0, 1, 2].map((k) => w(PDA.loaner(this.pk, k)))).instruction()], this.kp);
    if (usdc) await send("buy_mono", [await m.buyMono(new BN(this.tenPulls * 100_000_000)).accountsStrict({ player: this.pk, config: PDA.config, playerUsdc: usdcAta, treasury: cfg.treasury, monoMint: PDA.monoMint, playerMono: mono(this.kp), tokenProgram: spl.TOKEN_PROGRAM_ID }).instruction()], this.kp);
    await send("create_profile", [await m.createProfile().accountsStrict({ player: this.pk, season: PDA.season(SEASON), profile: PDA.rank(SEASON, this.pk), previous: PDA.rank((SEASON + 65535) % 65536, this.pk), systemProgram: web3.SystemProgram.programId }).instruction()], this.kp);
  }
  async summon() {
    const banner = PDA.banner(LEAGUE_BANNER);
    for (let n = 0; n < this.tenPulls; n++) {
      const key = web3.Keypair.generate().publicKey;
      const pull = PDA.pull(key);
      await send("pull", [await m.pull(10, { mono: {} }).accountsStrict({ player: this.pk, config: PDA.config, playerRecord: PDA.player(this.pk), banner, pity: PDA.pity(banner, this.pk), pull, randomnessAccount: key, monoMint: PDA.monoMint, playerMono: mono(this.kp), tokenProgram: spl.TOKEN_PROGRAM_ID, systemProgram: web3.SystemProgram.programId }).instruction()], this.kp);
      await this.reveal(pull, key, banner);
    }
  }
  /** Auto-reveal: wait past the target slot, re-roll a skipped target, forfeit an expired one. */
  async reveal(pull, key, banner) {
    for (let attempt = 0; attempt < 6; attempt++) {
      const p = await program.account.pull.fetch(pull);
      if (p.revealed) return;
      while (SLOT <= Number(p.targetSlot)) await sleep(150);
      const chars = Array.from({ length: p.count }, (_, k) => w(PDA.character(pull, k)[0]));
      const ix = await m.reveal().accountsStrict({ revealer: this.pk, puller: this.pk, banner, pity: PDA.pity(banner, this.pk), pull, randomnessAccount: key, systemProgram: web3.SystemProgram.programId, slotHashes: SLOT_HASHES }).remainingAccounts(chars).instruction();
      try { await send("reveal", [ix], this.kp); return; } catch (e) {
        if (e.name2 === "TargetSkipped") { await quiet(send("reroll_pull", [await m.rerollPull().accountsStrict({ pull, slotHashes: SLOT_HASHES }).instruction()], this.kp)); continue; }
        if (e.name2 === "RandomnessExpired") { await send("forfeit_pull", [await m.forfeitPull().accountsStrict({ pull, player: this.pk, banner, pity: PDA.pity(banner, this.pk), slotHashes: SLOT_HASHES }).instruction()], this.kp); return; }
        if (e.name2 === "RandomnessNotReady") { await sleep(400); continue; }
        throw e;
      }
    }
  }
  async owned() {
    const accs = await conn.getProgramAccounts(PID, { filters: [{ memcmp: { offset: 0, bytes: anchor.utils.bytes.bs58.encode(coder.accountDiscriminator("Character")) } }, { memcmp: { offset: 8, bytes: this.pk.toBase58() } }] });
    return accs.map((a) => ({ pk: a.pubkey, ...decode("Character", a.account.data) }));
  }
  /** Burns every duplicate into one main copy per hero (up to C6). */
  async ascendAll() {
    const mine = (await this.owned()).filter((c) => !c.loaner);
    const byHero = new Map();
    for (const c of mine) byHero.set(c.heroId, [...(byHero.get(c.heroId) ?? []), c]);
    for (const copies of byHero.values()) {
      const [main, ...dups] = copies;
      for (const dup of dups.slice(0, 6 - main.constellation)) {
        await quiet(send("ascend", [await m.ascend().accountsStrict({ owner: this.pk, main: main.pk, dup: dup.pk, banner: dup.banner }).instruction()], this.kp));
      }
    }
  }
  /** Up to three of the best non-3-star heroes plus the three best 3-stars: a valid pick (two 3-stars and a 3-star reserve) always exists. */
  async bring() {
    const best = new Map();
    for (const c of await this.owned()) {
      if (c.inBattle || c.listed) continue;
      const cur = best.get(c.heroId);
      if (!cur || c.constellation > cur.constellation || (cur.loaner && !c.loaner)) best.set(c.heroId, c);
    }
    const rank = (c) => HERO[c.heroId].stars * 10 + c.constellation;
    const all = [...best.values()].sort((a, b) => rank(b) - rank(a));
    const high = all.filter((c) => HERO[c.heroId].stars > 3).slice(0, 3);
    const low = all.filter((c) => HERO[c.heroId].stars === 3).slice(0, 3);
    return [...high, ...low];
  }
  profile() { return program.account.rankedProfile.fetch(PDA.rank(SEASON, this.pk)); }

  async run() {
    while (this.games < GAMES && Date.now() < DEADLINE) {
      const prof = await this.profile();
      if (prof.activeMatch) { await this.play(prof.activeMatch); continue; }
      if (!prof.queued) {
        const bring = await this.bring();
        const bucket = bucketOf(prof.rating);
        this.bringKeys = bring.map((c) => c.pk); this.bucket = bucket; this.joinedSlot = SLOT;
        try {
          // join_queue pairs on the spot when ranked::partner finds an entry, and then needs its profile and the match.
          const [own, below, above] = queues(bucket);
          const [mine, ...qs] = await conn.getMultipleAccountsInfo([PDA.rank(SEASON, this.pk), own, below, above], "confirmed");
          const ans = await ask(`partner ${SLOT} ${hex(mine.data)} ${qs.map((q) => (q ? hex(q.data) : "-")).join(" ")}`);
          const opp = ans === "none" ? null : new web3.PublicKey(ans);
          await send("join_queue", [await m.joinQueue(bucket, web3.PublicKey.default).accountsStrict({ player: this.pk, season: PDA.season(SEASON), profile: PDA.rank(SEASON, this.pk), queue: own, below, above, opponent: opp && PDA.rank(SEASON, opp), arenaMatch: opp && matchOf(this.pk, prof.nonce), systemProgram: web3.SystemProgram.programId }).remainingAccounts(bring.map((c) => w(c.pk))).instruction()], this.kp);
        } catch { await sleep(1000); continue; }
      } else if (SLOT > this.joinedSlot + EXPIRE_SLOTS - 50) {
        await quiet(this.leave());
      }
      await sleep(500);
    }
    const prof = await this.profile();
    if (prof.queued) await quiet(this.leave());
    this.done = true;
  }
  async leave() {
    await send("leave_queue", [await m.leaveQueue(this.pk).accountsStrict({ signer: this.pk, queue: PDA.queue(SEASON, this.bucket), profile: PDA.rank(SEASON, this.pk) }).remainingAccounts(this.bringKeys.map(w)).instruction()], this.kp);
  }

  async play(key) {
    const ctx = { salts: {}, payloads: {} };
    const idleAt = rand() < IDLE ? Math.floor(rand() * 8) : Infinity; // round at which this bot stops answering
    let side = null, last = 0, decided = false;
    const playKeys = [signer(this.pk), w(key)];
    for (;;) {
      const info = await conn.getAccountInfo(key, "confirmed");
      if (!info) break;
      const mt = decode("Match", info.data);
      side ??= mt.players[0].equals(this.pk) ? 0 : 1;
      const ph = variant(mt.phase);
      const round = mt.round;
      const idle = round >= idleAt;
      if (idle && !ctx.wentIdle) { ctx.wentIdle = true; stats.idles++; }
      if (ph === "finished") {
        if (!decided) { decided = true; record(key, mt); }
        if (side === 0 || Date.now() - last > 4000) await settle(key, mt);
        last ||= Date.now();
        await sleep(400); continue;
      }
      try {
        if (!idle) await this.act(key, mt, ph, side, ctx, playKeys, info.data);
        await claimIfLate(key, mt, ph, this.kp);
      } catch {}
      await sleep(250);
    }
    this.games++;
  }

  async act(key, mt, ph, side, ctx, playKeys, data) {
    const round = mt.round;
    if ((ph === "pickCommit" || ph === "turnCommit") && !mt.committed[side]) {
      const salt = randomBytes(32);
      const op = ph === "pickCommit" ? "pick" : "turn";
      const t0 = performance.now();
      const [payload, hash] = (await ask(`${op} ${this.policy} ${side} ${Math.floor(rand() * 2 ** 40)} ${key.toBase58()} ${hex(salt)} ${hex(data)}`)).split(" ");
      stats.thinkMs[this.policy].push(performance.now() - t0);
      ctx.salts[round] = salt; ctx.payloads[round] = Buffer.from(payload, "hex");
      await send(`commit_${op}`, [raw("commit", playKeys, Buffer.from(hash, "hex"))], this.kp);
    } else if (ph === "pickReveal" && !mt.picks[side] && ctx.payloads[round]) {
      const heroes = [0, 1].flatMap((s) => mt.bring[s].slice(0, mt.bringLen[s]).map((b) => r(PDA.hero(b.heroId))));
      await send("reveal_pick", [raw("reveal_pick", [...playKeys, ...heroes], Buffer.concat([ctx.payloads[round], ctx.salts[round]]))], this.kp);
    } else if (ph === "turnReveal" && !mt.revealed[side] && ctx.payloads[round]) {
      await send("reveal_turn", [raw("reveal_turn", playKeys, Buffer.concat([ctx.payloads[round], ctx.salts[round]]))], this.kp);
    } else if (ph === "replace" && mt.field.team[side][mt.field.active[side]].hp === 0) {
      const slot = Number(await ask(`replace ${this.policy} ${side} ${Math.floor(rand() * 2 ** 40)} ${hex(data)}`));
      await send("choose_replacement", [raw("choose_replacement", playKeys, Buffer.from([slot]))], this.kp);
    }
  }
}

/** Anyone may claim a timeout; bots claim for themselves once the other side is past its window. */
async function claimIfLate(key, mt, ph, kp) {
  const start = Number(mt.phaseStart);
  const late = [0, 1].map((i) => {
    if (ph === "pickCommit" || ph === "turnCommit") return !mt.committed[i] && SLOT > start + FREE_SLOTS + mt.bank[i] + 2;
    if (ph === "replace") return mt.field.team[i][mt.field.active[i]].hp === 0 && SLOT > start + FREE_SLOTS + mt.bank[i] + 2;
    if (ph === "pickReveal") return !mt.picks[i] && SLOT > start + REVEAL_SLOTS + 2;
    if (ph === "turnReveal") return !mt.revealed[i] && SLOT > start + REVEAL_SLOTS + 2;
    return false;
  });
  if (late[0] || late[1]) {
    await send("claim_match_timeout", [raw("claim_match_timeout", [signer(kp.publicKey), w(key)])], kp);
    timeouts.add(key.toBase58());
  }
}

// ---------- results ----------
const results = new Map(); // match -> record
const timeouts = new Set();
const stats = { idles: 0, thinkMs: { random: [], greedy: [], smart: [] } };
const botBy = new Map();

function record(key, mt) {
  const team = (s) => mt.snaps[s].map((sn) => {
    const b = mt.bring[s].slice(0, mt.bringLen[s]).find((x) => x.heroId === sn.heroId);
    return { hero: sn.heroId, stars: HERO[sn.heroId].stars, c: b?.constellation ?? 0 };
  });
  const picked = mt.snaps[0][0].heroId !== 0;
  results.set(key.toBase58(), {
    players: mt.players.map((p) => p.toBase58()), winner: mt.winner, turns: mt.field.turn, picked,
    teams: picked ? [team(0), team(1)] : null,
  });
}

async function settle(key, mt) {
  if (!mt.rated) {
    try {
      await send("rate_match", [await m.rateMatch().accountsStrict({ arenaMatch: key, profile0: PDA.rank(SEASON, mt.players[0]), profile1: PDA.rank(SEASON, mt.players[1]), leaderboard: PDA.leaderboard(SEASON) }).instruction()], admin);
    } catch { return; }
  }
  const chars = [0, 1].flatMap((s) => mt.bring[s].slice(0, mt.bringLen[s]).map((b) => w(b.character)));
  await quiet(send("close_match", [await m.closeMatch().accountsStrict({ arenaMatch: key, payer: mt.payer, config: PDA.config, monoMint: PDA.monoMint, seasonVault: PDA.seasonVault, escrow: null, mono0: null, mono1: null, tokenProgram: spl.TOKEN_PROGRAM_ID }).remainingAccounts(chars).instruction()], admin));
}

// ---------- the permissionless cranker: forms the neighbour pairs ranked::choose_pair opens with time ----------
const queues = (b) => [b, (b + 255) % 256, b + 1].map((x) => PDA.queue(SEASON, x));
const matchOf = (player, nonce) => PDA.match(player, new BN(((1n << 63n) | (BigInt(SEASON) << 40n) | BigInt(nonce.toString())).toString()));
async function crank() {
  while (bots.some((b) => !b.done)) {
    const infos = await conn.getMultipleAccountsInfo(Array.from({ length: 25 }, (_, b) => PDA.queue(SEASON, b))).catch(() => []);
    for (let b = 0; b < 25; b++) {
      if (!infos[b] || decode("Queue", infos[b].data).entries.length === 0) continue;
      const pools = [infos[b], infos[b - 1], infos[b + 1]].map((q) => (q ? hex(q.data) : "-"));
      const ans = await ask(`pair ${SLOT} ${pools.join(" ")}`);
      if (ans === "none") continue;
      const [a, bb] = ans.split(" ").map((s) => new web3.PublicKey(s));
      const prof = await program.account.rankedProfile.fetch(PDA.rank(SEASON, a));
      const [queue, below, above] = queues(b);
      const ix = await m.pairQueue().accountsStrict({ payer: admin.publicKey, season: PDA.season(SEASON), queue, below, above, profileA: PDA.rank(SEASON, a), profileB: PDA.rank(SEASON, bb), arenaMatch: matchOf(a, prof.nonce), systemProgram: web3.SystemProgram.programId }).instruction();
      await quiet(send("pair_queue", [ix], admin));
    }
    await sleep(400);
  }
}

// ---------- run ----------
const cfg = await setup();
const bots = Array.from({ length: N }, (_, i) => new Bot(i));
for (const b of bots) botBy.set(b.pk.toBase58(), b);
log(`setting up ${N} bots`);
await Promise.all(bots.map(async (b) => { await b.fund(cfg); await b.summon(); await b.ascendAll(); }));
log("rosters ready; league starts");
const tLeague = Date.now();
const progress = setInterval(() => log(`games ${bots.reduce((a, b) => a + b.games, 0)} done ${bots.filter((b) => b.done).length}/${N} decided ${results.size}`, JSON.stringify(Object.fromEntries(failures))), 30_000);
await Promise.all([crank(), ...bots.map((b) => b.run().catch((e) => { log("bot", b.i, "crashed:", e.message); b.done = true; }))]);
clearInterval(progress);
const leagueMinutes = (Date.now() - tLeague) / 60_000;
log("league over; checking");

const rated = [...ratedBySig.values()].flat();
const cu = {};
for (const [label, vals] of cuByIx) if (vals.length) cu[label] = { n: vals.length, mean: Math.round(vals.reduce((x, y) => x + y, 0) / vals.length), max: Math.max(...vals) };

const profiles = await Promise.all(bots.map(async (b) => ({ bot: b, p: await b.profile() })));
const board = await program.account.leaderboard.fetch(PDA.leaderboard(SEASON));
const tierNames = ["Bronze", "Silver", "Gold", "Platinum", "Diamond", "Master"];
const checks = {};

// 1. Conservation: every rated match nets zero (one K per match), so Σ(rating − 1000) is 0.
const sumDev = profiles.reduce((a, x) => a + (x.p.rating - 1000), 0);
const nonzero = rated.filter((e) => e.delta[0] + e.delta[1] !== 0);
checks.conservation = { ok: sumDev === 0 && nonzero.length === 0, sum_rating_minus_1000: sumDev, matches: rated.length, nonzero_matches: nonzero.length };
// 2. No double rating: one event per match, and games add up.
const perMatch = new Map();
for (const e of rated) perMatch.set(e.arenaMatch.toBase58(), (perMatch.get(e.arenaMatch.toBase58()) ?? 0) + 1);
const gamesSum = profiles.reduce((a, x) => a + x.p.games, 0);
checks.rated_once = { ok: [...perMatch.values()].every((n) => n === 1) && gamesSum === 2 * rated.length, events: rated.length, distinct_matches: perMatch.size, profile_games_sum: gamesSum, rate_failures_AlreadyRated: failures.get("rate_match: AlreadyRated") ?? 0 };
// 3. Tiers: the TS tier table against the program's rating::tier for every profile.
const tsTier = (x) => (x < 925 ? 0 : x < 1015 ? 1 : x < 1100 ? 2 : x < 1180 ? 3 : x < 1300 ? 4 : 5);
const tierPairs = await Promise.all(profiles.map(async (x) => [tsTier(x.p.rating), Number(await ask(`tier ${x.p.rating}`))]));
checks.tiers = { ok: tierPairs.every(([a, b]) => a === b), distribution: Object.fromEntries(tierNames.map((n, i) => [n, tierPairs.filter(([t]) => t === i).length])) };
// 4. Leaderboard: sorted, every row equals its profile, and it is exactly the players with games, by rating.
const rows = board.rows.map((x) => ({ player: x.player.toBase58(), rating: x.rating }));
// The board spans the whole season, which may hold earlier runs on the same validator: check it against every profile.
const seasonProfiles = new Map((await program.account.rankedProfile.all()).filter((x) => x.account.season === SEASON).map((x) => [x.account.player.toBase58(), x.account]));
const seasonPlayed = [...seasonProfiles.values()].filter((p) => p.games > 0).length;
const playedProfiles = profiles.filter((x) => x.p.games > 0).sort((a, b) => b.p.rating - a.p.rating);
checks.leaderboard = {
  ok: rows.every((x, i) => i === 0 || rows[i - 1].rating >= x.rating) && rows.every((x) => seasonProfiles.get(x.player)?.rating === x.rating) && rows.length === Math.min(100, seasonPlayed),
  rows: rows.length, players_with_games: playedProfiles.length, season_players_with_games: seasonPlayed,
};

// 5. Skill: mean rating by policy, with a Welch t statistic and a bootstrap interval on the gaps.
const byPolicy = Object.fromEntries(POLICIES.map((p) => [p, profiles.filter((x) => x.bot.policy === p).map((x) => x.p.rating)]));
const mean = (a) => a.reduce((x, y) => x + y, 0) / Math.max(1, a.length);
const sd = (a) => Math.sqrt(a.reduce((x, y) => x + (y - mean(a)) ** 2, 0) / Math.max(1, a.length - 1));
const welch = (a, b) => (mean(a) - mean(b)) / Math.sqrt(sd(a) ** 2 / a.length + sd(b) ** 2 / b.length);
function bootGap(a, b, n = 4000) {
  const gaps = [];
  for (let i = 0; i < n; i++) {
    const s = (x) => mean(Array.from({ length: x.length }, () => x[Math.floor(rand() * x.length)]));
    gaps.push(s(a) - s(b));
  }
  gaps.sort((x, y) => x - y);
  return { lo95: Math.round(gaps[Math.floor(n * 0.025)]), hi95: Math.round(gaps[Math.floor(n * 0.975)]), p_gap_le_0: gaps.filter((g) => g <= 0).length / n };
}
checks.skill_order = {
  ok: mean(byPolicy.smart) > mean(byPolicy.greedy) && mean(byPolicy.greedy) > mean(byPolicy.random),
  mean_rating: Object.fromEntries(POLICIES.map((p) => [p, Math.round(mean(byPolicy[p]) * 10) / 10])),
  sd: Object.fromEntries(POLICIES.map((p) => [p, Math.round(sd(byPolicy[p]))])),
  smart_minus_greedy: { gap: Math.round(mean(byPolicy.smart) - mean(byPolicy.greedy)), welch_t: Math.round(welch(byPolicy.smart, byPolicy.greedy) * 100) / 100, ...bootGap(byPolicy.smart, byPolicy.greedy) },
  greedy_minus_random: { gap: Math.round(mean(byPolicy.greedy) - mean(byPolicy.random)), welch_t: Math.round(welch(byPolicy.greedy, byPolicy.random) * 100) / 100, ...bootGap(byPolicy.greedy, byPolicy.random) },
};

// Win rates by policy matchup, by team rarity cost, by team constellations.
const policyOf = (k) => botBy.get(k)?.policy;
const wr = {};
const add = (k, won, drew) => { wr[k] ??= { games: 0, wins: 0, draws: 0 }; wr[k].games++; if (won) wr[k].wins++; if (drew) wr[k].draws++; };
const byCost = {}, byConst = {}, byRarityEdge = {};
const add2 = (o, k, won) => { o[k] ??= { games: 0, wins: 0 }; o[k].games++; if (won) o[k].wins++; };
for (const res of results.values()) {
  for (const s of [0, 1]) {
    const me = policyOf(res.players[s]), them = policyOf(res.players[1 - s]);
    const won = res.winner === s, drew = res.winner === null;
    add(`${me}`, won, drew); add(`${me} vs ${them}`, won, drew);
    if (res.teams && res.winner !== null) {
      const cost = res.teams[s].reduce((a, h) => a + (h.stars - 2), 0);
      const cons = res.teams[s].reduce((a, h) => a + h.c, 0);
      add2(byCost, `cost ${cost}`, won);
      add2(byConst, cons === 0 ? "C 0" : cons <= 2 ? "C 1-2" : cons <= 5 ? "C 3-5" : "C 6+", won);
      const edge = cost - res.teams[1 - s].reduce((a, h) => a + (h.stars - 2), 0);
      if (edge !== 0) add2(byRarityEdge, edge > 0 ? "higher team cost" : "lower team cost", won);
    }
  }
}
const heroWins = {};
for (const res of results.values()) if (res.teams && res.winner !== null) for (const s of [0, 1]) for (const h of res.teams[s]) add2(heroWins, h.hero, res.winner === s);

const report = {
  measured: true, rpc: arg.rpc, bots: N, games_target: GAMES, idle_prob: IDLE, seed: Number(arg.seed),
  league_minutes: Math.round(leagueMinutes * 10) / 10, matches: results.size, matches_per_minute: Math.round((results.size / leagueMinutes) * 10) / 10,
  rated_matches: rated.length, timeouts_claimed: timeouts.size, bots_went_idle: stats.idles, draws: [...results.values()].filter((x) => x.winner === null).length,
  repeat_k0: rated.filter((e) => e.repeat).length, mean_turns: Math.round(mean([...results.values()].filter((x) => x.picked).map((x) => x.turns)) * 10) / 10,
  games_per_bot: { min: Math.min(...profiles.map((x) => x.p.games)), max: Math.max(...profiles.map((x) => x.p.games)), mean: Math.round(mean(profiles.map((x) => x.p.games)) * 10) / 10 },
  checks, win_rates: { by_policy: wr, by_team_cost: byCost, by_team_constellations: byConst, by_rarity_edge: byRarityEdge, by_hero: heroWins },
  think_ms: Object.fromEntries(POLICIES.map((p) => [p, Math.round(mean(stats.thinkMs[p]) * 10) / 10])),
  failures: Object.fromEntries([...failures].sort((a, b) => b[1] - a[1])), cu_per_instruction: cu,
  top10: rows.slice(0, 10).map((x) => ({ ...x, policy: policyOf(x.player), tenPulls: botBy.get(x.player)?.tenPulls })),
  rosters: { pulls_by_policy: Object.fromEntries(POLICIES.map((p) => [p, mean(bots.filter((b) => b.policy === p).map((b) => b.tenPulls))])) },
};
const out = arg.out ?? path.join(ROOT, `scripts/league/report-${N}.json`);
writeFileSync(out, JSON.stringify(report, null, 2));
log("checks", Object.fromEntries(Object.entries(checks).map(([k, v]) => [k, v.ok])));
log("mean rating", checks.skill_order.mean_rating, "matches", results.size, "per min", report.matches_per_minute);
log("wrote", out);
for (const b of brains) b.p.kill();
process.exit(Object.values(checks).every((c) => c.ok) ? 0 : 1);
