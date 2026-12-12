// Black-box suite for the v4 program on any cluster: RPC_URL, PROGRAM_ID (default: the IDL address), ANCHOR_WALLET (the admin).
// Run `npm run setup` first so the program is initialized and seeded. Fresh burner wallets each run; the admin funds them
// (SOL by transfer, USDC by mint when it is the mint authority, else by transfer from its own USDC account) and takes the SOL back at the end.
import assert from "node:assert/strict";
import test from "node:test";
import { createHash, randomBytes } from "node:crypto";
import { EventParser } from "@coral-xyz/anchor";
import BN from "bn.js";
import { Keypair, LAMPORTS_PER_SOL, PublicKey, SystemProgram, TransactionInstruction } from "@solana/web3.js";
import {
  createAssociatedTokenAccountIdempotentInstruction, createMintToInstruction, createTransferInstruction, getAccount, getMint,
} from "@solana/spl-token";
import { PDA, SLOT_HASHES, TOKEN, UNIT, acct, admin, ata, bn, connection, errorName, ID, idl, m, program, send, sleep, waitPastSlot } from "../lib.ts";

const MONO = Number(UNIT);
const A = Keypair.generate(), B = Keypair.generate();
const mono = (w: PublicKey) => ata(w, PDA.monoMint);
const monoBal = async (w: PublicKey) => (await getAccount(connection, mono(w))).amount;
const vaultBal = async () => (await getAccount(connection, PDA.seasonVault)).amount;
const supply = async () => (await getMint(connection, PDA.monoMint)).supply;
const stardust = async (w: PublicKey): Promise<bigint> => BigInt((await acct("player").fetch(PDA.player(w))).stardust.toString());
const exists = async (k: PublicKey) => (await connection.getAccountInfo(k)) !== null;
const meta = (pubkey: PublicKey, isWritable = false, isSigner = false) => ({ pubkey, isWritable, isSigner });

async function fails(p: Promise<unknown>, ...names: string[]) {
  try { await p; } catch (e) {
    const got = errorName(e);
    assert.ok(names.includes(got), `expected ${names.join(" or ")}, got ${got}`);
    return;
  }
  assert.fail(`expected ${names.join(" or ")} but the transaction succeeded`);
}

async function eventsOf(sig: string, name: string): Promise<any[]> {
  for (let i = 0; i < 20; i++) {
    const tx = await connection.getTransaction(sig, { commitment: "confirmed", maxSupportedTransactionVersion: 0 });
    if (tx) return [...new EventParser(ID, program.coder).parseLogs(tx.meta?.logMessages ?? [])].filter((e) => e.name.toLowerCase() === name.toLowerCase()).map((e) => e.data);
    await sleep(300);
  }
  throw new Error(`transaction ${sig} is not readable`);
}

// ---- cluster facts ------------------------------------------------------------------------------
const config: any = await acct("config").fetch(PDA.config);
const usdcMint: PublicKey = config.usdcMint, treasury: PublicKey = config.treasury;
assert.ok(admin.publicKey.equals(config.admin), "ANCHOR_WALLET must be the config admin");
const mintAuthority = (await getMint(connection, usdcMint)).mintAuthority;
const adminUsdc = ata(admin.publicKey, usdcMint);
const loanerIds: number[] = config.loaners;
console.log(`cluster ${connection.rpcEndpoint}\nprogram ${ID.toBase58()}\nburners A ${A.publicKey.toBase58()} B ${B.publicKey.toBase58()}`);

async function fundSol(to: Keypair, sol: number) {
  await send([SystemProgram.transfer({ fromPubkey: admin.publicKey, toPubkey: to.publicKey, lamports: sol * LAMPORTS_PER_SOL })], [admin]);
}
async function fundUsdc(to: PublicKey, usdc: number) {
  const dest = ata(to, usdcMint), amount = BigInt(usdc) * UNIT;
  const pay = admin.publicKey.equals(mintAuthority ?? PublicKey.default)
    ? createMintToInstruction(usdcMint, dest, admin.publicKey, amount)
    : createTransferInstruction(adminUsdc, dest, admin.publicKey, amount);
  await send([createAssociatedTokenAccountIdempotentInstruction(admin.publicKey, dest, to, usdcMint), pay], [admin]);
}

const registerIx = async (p: PublicKey) => m.register().accountsStrict({ player: p, config: PDA.config, playerRecord: PDA.player(p), monoMint: PDA.monoMint, playerMono: mono(p), ...TOKEN })
  .remainingAccounts([0, 1, 2].map((i) => meta(PDA.loaner(p, i), true))).instruction();
const buyMonoIx = async (p: PublicKey, mono_: number) => m.buyMono(bn(BigInt(mono_) * UNIT))
  .accountsStrict({ player: p, config: PDA.config, playerUsdc: ata(p, usdcMint), treasury, monoMint: PDA.monoMint, playerMono: mono(p), tokenProgram: TOKEN.tokenProgram }).instruction();

// ---- summon helpers (SlotHashes randomness) -------------------------------------------------------
type Pulled = { pull: PublicKey; chars: PublicKey[]; heroes: number[]; serials: number[] };

async function pullIx(w: Keypair, bannerId: number, count: 1 | 10, pay: "mono" | "stardust") {
  const key = Keypair.generate().publicKey, banner = PDA.banner(bannerId);
  const ix = await m.pull(count, { [pay]: {} }).accountsStrict({ player: w.publicKey, config: PDA.config, playerRecord: PDA.player(w.publicKey), banner, pity: PDA.pity(banner, w.publicKey), pull: PDA.pull(key), randomnessAccount: key, monoMint: PDA.monoMint, playerMono: mono(w.publicKey), tokenProgram: TOKEN.tokenProgram, systemProgram: TOKEN.systemProgram }).instruction();
  return { ix, pull: PDA.pull(key) };
}

/** Waits for the target slot, then reveals. A skipped target is re-rolled. `revealer` may be any wallet. */
async function reveal(pull: PublicKey, revealer: Keypair): Promise<Pulled> {
  for (let attempt = 0; attempt < 8; attempt++) {
    const p = await acct("pull").fetch(pull);
    await waitPastSlot(Number(p.targetSlot));
    const chars = Array.from({ length: p.count }, (_, i) => PDA.character(pull, i));
    const ix = await m.reveal().accountsStrict({ revealer: revealer.publicKey, puller: p.player, banner: p.banner, pity: PDA.pity(p.banner, p.player), pull, randomnessAccount: p.randomness, systemProgram: TOKEN.systemProgram, slotHashes: SLOT_HASHES })
      .remainingAccounts(chars.map((c) => meta(c, true))).instruction();
    try {
      const [ev] = await eventsOf(await send([ix], [revealer], 600_000), "PullRevealed");
      return { pull, chars, heroes: ev.heroes, serials: ev.serials };
    } catch (e) {
      const name = errorName(e);
      if (name === "RandomnessNotReady") { await sleep(500); continue; }
      if (name === "TargetSkipped") { await send([await m.rerollPull().accountsStrict({ pull, slotHashes: SLOT_HASHES }).instruction()], [revealer]); continue; }
      throw e;
    }
  }
  throw new Error("the pull never became revealable");
}
async function summon(w: Keypair, bannerId: number, count: 1 | 10, pay: "mono" | "stardust" = "mono", revealer = w) {
  const { ix, pull } = await pullIx(w, bannerId, count, pay);
  await send([ix], [w]);
  return reveal(pull, revealer);
}

type Card = { pk: PublicKey; heroId: number; constellation: number; loaner: boolean; soulbound: boolean };
const owned = async (w: PublicKey, loaners = false): Promise<Card[]> => {
  const all = await acct("character").all([{ memcmp: { offset: 8, bytes: w.toBase58() } }]);
  return all.map((x: any) => ({ pk: x.publicKey, heroId: x.account.heroId, constellation: x.account.constellation, loaner: x.account.loaner, soulbound: x.account.soulbound })).filter((c: Card) => loaners || !c.loaner);
};
/** Duplicates: every copy of a hero after its first, with that first copy as the main. */
const spares = (cards: Card[]) => {
  const byHero = new Map<number, Card[]>();
  for (const c of cards) byHero.set(c.heroId, [...(byHero.get(c.heroId) ?? []), c]);
  return [...byHero.values()].flatMap(([main, ...dups]) => dups.map((dup) => ({ main, dup })));
};

// ---- 1. cluster state --------------------------------------------------------------------------
test("config holds the locked economy numbers", () => {
  assert.equal(config.monoPrice.toString(), "100000", "1 MONO = 0.10 USDC");
  assert.equal(config.resaleFeeBps, 500, "5% market fee");
  assert.equal(config.tables.length, 5);
  assert.equal(config.tables[0].stake.toString(), String(10 * MONO));
  assert.equal(config.tables[0].rakeBps, 800);
  assert.equal(config.rakeCap.toString(), String(150 * MONO));
  assert.equal(config.pveCap.toString(), String(100 * MONO));
  assert.equal(loanerIds.length, 3, "loaners are set");
});

test("heroes, both banners and the PvE enemies are seeded", async () => {
  for (const id of loanerIds) assert.ok(await exists(PDA.hero(id)), `hero ${id}`);
  const b1 = await acct("banner").fetch(PDA.banner(1)), b2 = await acct("banner").fetch(PDA.banner(2));
  assert.equal(b1.price.toString(), String(10 * MONO));
  assert.equal(b1.acceptsSoft, true);
  assert.equal(b2.acceptsSoft, false);
  assert.ok((await acct("enemy").all()).length >= 1);
});

test("initialize a second time is refused and the config is unchanged", async () => {
  const before = (await connection.getAccountInfo(PDA.config))!.data;
  const ix = await m.initialize(bn(1), bn(0), 0, bn(1), bn(1), config.tables, bn(1))
    .accountsStrict({ admin: admin.publicKey, config: PDA.config, monoMint: PDA.monoMint, seasonVault: PDA.seasonVault, usdcMint, treasury, ...TOKEN }).instruction();
  await assert.rejects(send([ix], [admin]));
  assert.deepEqual((await connection.getAccountInfo(PDA.config))!.data, before);
});

test("a non-admin cannot create a hero", async () => {
  const hero = (await acct("heroDef").fetch(PDA.hero(loanerIds[0])));
  await fundSol(A, 1.2);
  await fails(send([await m.createHero(9_999, { rarity: hero.rarity, stats: hero.stats, kit: hero.kit, constellations: hero.constellations, element: hero.element })
    .accountsStrict({ admin: A.publicKey, config: PDA.config, hero: PDA.hero(9_999), systemProgram: TOKEN.systemProgram }).instruction()], [A]), "NotAdmin");
  assert.equal(await exists(PDA.hero(9_999)), false);
});

// ---- 2. register, loaners, buy MONO ---------------------------------------------------------------
test("register creates the player record and lends the three loaner heroes", async () => {
  await fundSol(B, 0.6);
  for (const p of [A, B]) await send([await registerIx(p.publicKey)], [p]);
  const record = await acct("player").fetch(PDA.player(A.publicKey));
  assert.equal(record.stardust.toString(), "0");
  const loaners = await owned(A.publicKey, true);
  assert.deepEqual(loaners.map((c) => c.heroId).sort(), [...loanerIds].sort());
  assert.ok(loaners.every((c) => c.loaner));
  assert.equal(await monoBal(A.publicKey), BigInt(config.starterGrant.toString()));
});

test("register twice fails and grants nothing", async () => {
  const before = await monoBal(A.publicKey);
  await assert.rejects(send([await registerIx(A.publicKey)], [A]));
  assert.equal(await monoBal(A.publicKey), before);
});

test("buy_mono swaps USDC for MONO at 0.10 USDC each and pays the treasury", async () => {
  await fundUsdc(A.publicKey, 55);
  await fundUsdc(B.publicKey, 12);
  const t0 = (await getAccount(connection, treasury)).amount, s0 = await supply();
  await send([await buyMonoIx(A.publicKey, 500)], [A]);
  await send([await buyMonoIx(B.publicKey, 100)], [B]);
  assert.equal(await monoBal(A.publicKey), 500n * UNIT);
  assert.equal(await monoBal(B.publicKey), 100n * UNIT);
  assert.equal((await getAccount(connection, treasury)).amount - t0, 60n * UNIT, "600 MONO cost 60 USDC");
  assert.equal(await supply() - s0, 600n * UNIT);
});

test("buy_mono without enough USDC fails with NotEnoughUsdc", async () => {
  await fails(send([await buyMonoIx(B.publicKey, 1_000)], [B]), "NotEnoughUsdc");
});

// ---- 3. summon -----------------------------------------------------------------------------------
test("summon x1 burns the price and reveals one numbered hero", async () => {
  const before = await monoBal(A.publicKey), s0 = await supply();
  const r = await summon(A, 1, 1);
  assert.equal(r.heroes.length, 1);
  assert.equal(before - await monoBal(A.publicKey), 10n * UNIT);
  assert.equal(s0 - await supply(), 10n * UNIT, "MONO supply drops by the burn");
  const c = await acct("character").fetch(r.chars[0]);
  assert.ok(c.owner.equals(A.publicKey));
  assert.equal(c.heroId, r.heroes[0]);
  assert.equal(c.serial, r.serials[0]);
});

test("summon x10 is revealed by another wallet and the heroes still go to the puller", async () => {
  const before = await monoBal(A.publicKey);
  const r = await summon(A, 1, 10, "mono", B);
  assert.equal(r.chars.length, 10);
  assert.equal(before - await monoBal(A.publicKey), 100n * UNIT);
  for (const [i, pk] of r.chars.entries()) {
    const c = await acct("character").fetch(pk);
    assert.ok(c.owner.equals(A.publicKey), `card ${i} belongs to the puller`);
    assert.equal(c.heroId, r.heroes[i]);
  }
});

test("a second pull while one is unrevealed is refused with PullInFlight", async () => {
  const first = await pullIx(A, 1, 1, "mono");
  await send([first.ix], [A]);
  await fails(send([(await pullIx(A, 1, 1, "mono")).ix], [A]), "PullInFlight");
  await reveal(first.pull, A);
});

test("pull with a count other than 1 or 10 fails with BadPullCount", async () => {
  await fails(send([(await pullIx(A, 1, 3 as 1, "mono")).ix], [A]), "BadPullCount");
});

// ---- 4. Stardust: missions and a Stardust summon ---------------------------------------------------
test("claim_missions pays 200 Stardust once per 30-day period", async () => {
  const claim = async () => m.claimMissions().accountsStrict({ player: A.publicKey, config: PDA.config, playerRecord: PDA.player(A.publicKey) }).instruction();
  const g0 = BigInt((await acct("config").fetch(PDA.config)).stardustGranted.toString());
  await send([await claim()], [A]);
  assert.equal(await stardust(A.publicKey), 200n * UNIT);
  assert.equal(BigInt((await acct("config").fetch(PDA.config)).stardustGranted.toString()) - g0, 200n * UNIT);
  await fails(send([await claim()], [A]), "MissionsClaimed");
});

test("a Stardust summon works on the soft banner and is refused on the premium banner", async () => {
  const mono0 = await monoBal(A.publicKey), d0 = await stardust(A.publicKey), burned0 = BigInt((await acct("config").fetch(PDA.config)).stardustBurned.toString());
  const r = await summon(A, 1, 1, "stardust");
  assert.equal(r.heroes.length, 1);
  assert.equal(d0 - await stardust(A.publicKey), 10n * UNIT);
  assert.equal(await monoBal(A.publicKey), mono0, "Stardust summons leave MONO alone");
  assert.equal(BigInt((await acct("config").fetch(PDA.config)).stardustBurned.toString()) - burned0, 10n * UNIT);
  await fails(send([(await pullIx(A, 2, 1, "stardust")).ix], [A]), "SoftNotAccepted");
  const bound = (await owned(A.publicKey)).filter((c) => c.soulbound);
  assert.equal(bound.length, 1, "the Stardust summon's hero is soulbound");
  await fails(send([await m.list(bn(5n * UNIT)).accountsStrict({ owner: A.publicKey, character: bound[0].pk, listing: PDA.listing(bound[0].pk), systemProgram: TOKEN.systemProgram }).instruction()], [A]), "Soulbound");
});

// ---- 5. market, ascend, fuse ----------------------------------------------------------------------
let sold: Card, ascendPair: { main: Card; dup: Card }, fusePair: { main: Card; dup: Card };
test("the collection holds enough duplicates (summons more if the draw was unlucky)", async () => {
  for (let round = 0; round < 4; round++) {
    if (spares(await owned(A.publicKey)).length >= 3) break;
    await summon(A, 1, 10);
  }
  const pairs = spares(await owned(A.publicKey));
  assert.ok(pairs.length >= 3, "need three duplicates for the market, ascend and fuse");
  pairs.sort((a, b) => Number(a.dup.soulbound) - Number(b.dup.soulbound)); // a soulbound copy can't be the one sold
  [{ dup: sold }, ascendPair, fusePair] = pairs;
});

test("a loaner cannot be listed", async () => {
  const [loaner] = await owned(A.publicKey, true).then((all) => all.filter((c) => c.loaner));
  await fails(send([await m.list(bn(5n * UNIT)).accountsStrict({ owner: A.publicKey, character: loaner.pk, listing: PDA.listing(loaner.pk), systemProgram: TOKEN.systemProgram }).instruction()], [A]), "LoanerLocked");
});

test("list, cancel and relist a hero in MONO", async () => {
  const listIx = async (price: bigint) => m.list(bn(price)).accountsStrict({ owner: A.publicKey, character: sold.pk, listing: PDA.listing(sold.pk), systemProgram: TOKEN.systemProgram }).instruction();
  await send([await listIx(50n * UNIT)], [A]);
  assert.equal((await acct("listing").fetch(PDA.listing(sold.pk))).price.toString(), String(50 * MONO));
  assert.equal((await acct("character").fetch(sold.pk)).listed, true);
  await send([await m.cancel().accountsStrict({ seller: A.publicKey, character: sold.pk, listing: PDA.listing(sold.pk) }).instruction()], [A]);
  assert.equal(await exists(PDA.listing(sold.pk)), false);
  await send([await listIx(50n * UNIT)], [A]);
});

const buyIx = async (buyer: PublicKey, expected: bigint) => m.buy(bn(expected)).accountsStrict({ buyer, config: PDA.config, character: sold.pk, listing: PDA.listing(sold.pk), seller: A.publicKey, monoMint: PDA.monoMint, buyerMono: mono(buyer), sellerMono: mono(A.publicKey), seasonVault: PDA.seasonVault, tokenProgram: TOKEN.tokenProgram }).instruction();

test("buy refuses a changed price and the seller's own listing", async () => {
  await fails(send([await buyIx(B.publicKey, 49n * UNIT)], [B]), "PriceChanged");
  await fails(send([await buyIx(A.publicKey, 50n * UNIT)], [A]), "BuyingOwnListing");
});

test("buy moves the hero and splits 50 MONO into 47.5 to the seller and 2.5 to the season vault", async () => {
  const [a0, b0, v0, s0] = [await monoBal(A.publicKey), await monoBal(B.publicKey), await vaultBal(), await supply()];
  await send([await buyIx(B.publicKey, 50n * UNIT)], [B]);
  assert.equal(b0 - await monoBal(B.publicKey), 50n * UNIT);
  assert.equal(await monoBal(A.publicKey) - a0, 47_500_000n, "seller gets price minus 5%");
  assert.equal(await vaultBal() - v0, 2_500_000n, "the 5% fee goes to the season vault");
  assert.equal(await supply(), s0, "the fee is a transfer, not a burn");
  const c = await acct("character").fetch(sold.pk);
  assert.ok(c.owner.equals(B.publicKey));
  assert.equal(c.listed, false);
  assert.equal(await exists(PDA.listing(sold.pk)), false);
});

test("ascend refuses two different heroes and merges a duplicate into its main", async () => {
  const mine = await owned(A.publicKey);
  const other = mine.find((c) => c.heroId !== ascendPair.main.heroId)!;
  const ascendIx = (main: Card, dup: Card) => m.ascend().accountsStrict({ owner: A.publicKey, main: main.pk, dup: dup.pk, banner: PDA.banner(1) }).instruction();
  const dupBanner = (await acct("character").fetch(ascendPair.dup.pk)).banner;
  await fails(ascendIx(ascendPair.main, other).then((ix) => send([ix], [A])), "NotSameHero", "WrongBanner");
  const before = (await acct("character").fetch(ascendPair.main.pk)).constellation;
  const ix = await m.ascend().accountsStrict({ owner: A.publicKey, main: ascendPair.main.pk, dup: ascendPair.dup.pk, banner: dupBanner }).instruction();
  await send([ix], [A]);
  assert.equal((await acct("character").fetch(ascendPair.main.pk)).constellation, before + 1);
  assert.equal(await exists(ascendPair.dup.pk), false, "the duplicate is burned");
});

test("fuse burns a duplicate for shards and never pays MONO", async () => {
  const reward = BigInt(config.fuseReward[3 - Math.floor(fusePair.dup.heroId / 100)]);
  const banner = (await acct("character").fetch(fusePair.dup.pk)).banner;
  const [shards0, mono0] = [BigInt((await acct("player").fetch(PDA.player(A.publicKey))).shards.toString()), await monoBal(A.publicKey)];
  await send([await m.fuse().accountsStrict({ owner: A.publicKey, config: PDA.config, playerRecord: PDA.player(A.publicKey), keep: fusePair.main.pk, dup: fusePair.dup.pk, banner }).instruction()], [A]);
  assert.equal(BigInt((await acct("player").fetch(PDA.player(A.publicKey))).shards.toString()) - shards0, reward);
  assert.equal(await monoBal(A.publicKey), mono0);
  assert.equal(await exists(fusePair.dup.pk), false);
});

// ---- 6. PvE for Stardust ---------------------------------------------------------------------------
test("a PvE battle commits a move, resolves from SlotHashes and pays Stardust on a win", async () => {
  const enemy = (await acct("enemy").all()).map((e: any) => ({ pk: e.publicKey, ...e.account })).sort((x: any, y: any) => Number(x.reward) - Number(y.reward))[0];
  const loaners = (await owned(A.publicKey, true)).filter((c) => c.loaner);
  let wins = 0;
  for (const card of loaners) {
    const battle = PDA.battle(card.pk), s0 = await stardust(A.publicKey);
    await send([await m.startPve().accountsStrict({ player: A.publicKey, config: PDA.config, playerRecord: PDA.player(A.publicKey), character: card.pk, hero: PDA.hero(card.heroId), enemy: enemy.pk, enemyHero: PDA.hero(enemy.heroId), battle, systemProgram: TOKEN.systemProgram }).instruction()], [A]);
    assert.equal((await acct("character").fetch(card.pk)).inBattle, true);
    let finished: any = null;
    for (let round = 0; round < 60 && !finished; round++) {
      for (const move of ["burst", "skill", "basic"]) {
        try { await send([await m.commitPveTurn({ [move]: {} }).accountsStrict({ player: A.publicKey, config: PDA.config, battle, character: card.pk, hero: PDA.hero(card.heroId) }).instruction()], [A]); break; }
        catch (e) { if (!["SkillOnCooldown", "NotEnoughEnergy"].includes(errorName(e))) throw e; }
      }
      await waitPastSlot(Number((await acct("battle").fetch(battle)).pendingTargetSlot));
      const resolve = await m.resolvePveTurn().accountsStrict({ resolver: A.publicKey, config: PDA.config, battle, slotHashes: SLOT_HASHES, playerRecord: PDA.player(A.publicKey), character: card.pk, hero: PDA.hero(card.heroId), enemy: enemy.pk, enemyHero: PDA.hero(enemy.heroId), challenger: A.publicKey }).instruction();
      for (let attempt = 0; attempt < 6 && !finished; attempt++) {
        try { [finished] = [(await eventsOf(await send([resolve], [A], 600_000), "BattleFinished"))[0] ?? false]; break; }
        catch (e) { if (errorName(e) !== "RandomnessNotReady") throw e; await sleep(500); }
      }
      if (finished === false) finished = null;
      if (!finished && !(await exists(battle))) break;
    }
    assert.equal(await exists(battle), false, "a finished battle closes");
    assert.equal((await acct("character").fetch(card.pk)).inBattle, false);
    const payout = BigInt(finished?.payout?.toString() ?? 0);
    assert.equal(await stardust(A.publicKey) - s0, payout, "Stardust grows by exactly the payout");
    if (payout > 0n) { wins++; break; }
  }
  assert.ok(wins > 0, "at least one loaner beats the weakest enemy");
});

// ---- 7. 3v3 commit-reveal ---------------------------------------------------------------------------
const DOMAIN = Buffer.from("monomons:arena:v1");
const u16le = (n: number) => { const b = Buffer.alloc(2); b.writeUInt16LE(n); return b; };
const rawIx = (name: string, keys: ReturnType<typeof meta>[], data = Buffer.alloc(0)) =>
  new TransactionInstruction({ programId: ID, keys, data: Buffer.concat([Buffer.from(idl.instructions.find((i: any) => i.name === name).discriminator), data]) });
const pickBytes = (ban: number, picks: number[]) => Buffer.concat([u16le(ban), Buffer.from(picks), Buffer.from([0])]);
const useBytes = (move: number) => Buffer.from([0, move]);
const switchBytes = (slot: number) => Buffer.from([1, slot]);
const MOVE_CYCLE = [2, 1, 0];

type MatchState = any;
const variant = (e: object) => Object.keys(e)[0];
const hp = (mt: MatchState, side: number, slot: number) => mt.field.team[side][slot].hp as number;
const activeDown = (mt: MatchState, side: number) => hp(mt, side, mt.field.active[side]) === 0;
const firstAlive = (mt: MatchState, side: number) => [0, 1, 2].find((i) => hp(mt, side, i) > 0) ?? 0;

/** Plays a match to Finished with both wallets: pick the whole bring, then A cycles Burst, Skill, Basic and B only uses Basic, so the match is decisive. Illegal moves resolve as Basic. */
async function playMatch(key: PublicKey, players: Keypair[]): Promise<MatchState> {
  const saved: Record<number, { round: number; payload: Buffer; salt: Buffer }> = {};
  const IGNORE = ["AlreadyCommitted", "WrongPhase", "BadReveal"];
  for (let step = 0; step < 1_500; step++) {
    const mt: MatchState = await acct("match").fetch(key);
    const phase = variant(mt.phase);
    if (phase === "finished") return mt;
    const side = (i: number) => mt.players[i].equals(players[0].publicKey) ? 0 : 1;
    const acted = await Promise.all([0, 1].map(async (i) => {
      const s = side(i), kp = players[i], keys = [meta(kp.publicKey, false, true), meta(key, true)];
      const commit = async (payload: Buffer) => {
        const salt = randomBytes(32);
        const hash = createHash("sha256").update(Buffer.concat([DOMAIN, ID.toBuffer(), key.toBuffer(), Buffer.from(mt.rulesHash), u16le(mt.round), Buffer.from([s]), payload, salt])).digest();
        saved[s] = { round: mt.round, payload, salt };
        await send([rawIx("commit", keys, hash)], [kp]);
      };
      try {
        if (phase === "pickCommit" && !mt.committed[s]) await commit(pickBytes(0, [0, 1, 2]));
        else if (phase === "turnCommit" && !mt.committed[s]) await commit(activeDown(mt, s) ? switchBytes(firstAlive(mt, s)) : useBytes(kp === A ? MOVE_CYCLE[mt.round % 3] : 0));
        else if (phase === "pickReveal" && !mt.picks[s] && saved[s]) {
          const heroes = [0, 1].flatMap((x) => mt.bring[x].slice(0, mt.bringLen[x]).map((b: any) => meta(PDA.hero(b.heroId))));
          await send([rawIx("reveal_pick", [...keys, ...heroes], Buffer.concat([saved[s].payload, saved[s].salt]))], [kp], 600_000);
        } else if (phase === "turnReveal" && !mt.revealed[s] && saved[s]) await send([rawIx("reveal_turn", keys, Buffer.concat([saved[s].payload, saved[s].salt]))], [kp], 600_000);
        else if (phase === "replace" && activeDown(mt, s)) await send([rawIx("choose_replacement", keys, Buffer.from([firstAlive(mt, s)]))], [kp]);
        else return false;
        return true;
      } catch (e) { if (IGNORE.includes(errorName(e))) return false; throw e; }
    }));
    if (!acted.some(Boolean)) await sleep(250);
  }
  throw new Error("the match did not finish");
}

const loanerCards = async (w: PublicKey) => (await owned(w, true)).filter((c) => c.loaner).sort((x, y) => x.heroId - y.heroId);
const chars = (cs: PublicKey[]) => cs.map((c) => meta(c, true));
const bringOf = (mt: MatchState) => [0, 1].flatMap((s) => mt.bring[s].slice(0, mt.bringLen[s]).map((b: any) => b.character as PublicKey));

test("a staked direct 3v3 match runs by commit-reveal to a settlement that pays the winner and splits the rake 60/40", async () => {
  const stake = 10n * UNIT, nonce = bn(Math.floor(Math.random() * 2 ** 48));
  const key = PDA.match(A.publicKey, nonce), escrow = PDA.matchEscrow(key);
  const mine = await loanerCards(A.publicKey), theirs = await loanerCards(B.publicKey);
  const [a0, b0, v0, s0] = [await monoBal(A.publicKey), await monoBal(B.publicKey), await vaultBal(), await supply()];
  await send([await m.createMatch(nonce, B.publicKey, PublicKey.default, bn(stake)).accountsStrict({ creator: A.publicKey, config: PDA.config, arenaMatch: key, escrow, monoMint: PDA.monoMint, creatorMono: mono(A.publicKey), tokenProgram: TOKEN.tokenProgram, systemProgram: TOKEN.systemProgram })
    .remainingAccounts(chars(mine.map((c) => c.pk))).instruction()], [A], 600_000);
  await send([await m.joinMatch(PublicKey.default).accountsStrict({ joiner: B.publicKey, arenaMatch: key, escrow, joinerMono: mono(B.publicKey), tokenProgram: TOKEN.tokenProgram })
    .remainingAccounts(chars(theirs.map((c) => c.pk))).instruction()], [B], 600_000);
  assert.equal((await getAccount(connection, escrow)).amount, 2n * stake, "both stakes are escrowed");

  const done = await playMatch(key, [A, B]);
  assert.ok(done.rated === false && done.ranked === false);
  await send([await m.closeMatch().accountsStrict({ arenaMatch: key, payer: done.payer, config: PDA.config, monoMint: PDA.monoMint, seasonVault: PDA.seasonVault, escrow, mono0: mono(done.players[0]), mono1: mono(done.players[1]), tokenProgram: TOKEN.tokenProgram })
    .remainingAccounts(chars(bringOf(done))).instruction()], [admin], 800_000);

  const [a1, b1] = [await monoBal(A.publicKey), await monoBal(B.publicKey)];
  if (done.winner === null) {
    assert.equal(a1, a0); assert.equal(b1, b0); assert.equal(await supply(), s0, "a draw refunds both stakes with no rake");
  } else {
    const rake = 1_600_000n, burn = 960_000n, win = done.players[done.winner].equals(A.publicKey) ? "A" : "B";
    assert.equal(win === "A" ? a1 - a0 : b1 - b0, 2n * stake - rake - stake, "the winner nets the pot minus the 8% rake, minus its own stake");
    assert.equal(win === "A" ? b0 - b1 : a0 - a1, stake);
    assert.equal(await vaultBal() - v0, rake - burn, "40% of the rake goes to the season vault");
    assert.equal(s0 - await supply(), burn, "60% of the rake is burned");
  }
  assert.equal(await exists(escrow), false);
  assert.equal((await acct("character").fetch(mine[0].pk)).inBattle, false, "the bring unlocks");
  console.log(`  direct match: winner ${done.winner === null ? "draw" : done.winner}, ${done.field.turn} turns, transcript ${Buffer.from(done.transcript).toString("hex").slice(0, 16)}`);
});

test("a ranked match pairs two queued players, rates once, and conserves rating", async () => {
  const season = 1, bucketOf = (r: number) => Math.min(Math.max(Math.floor((r - 800) / 100), 0), 5);
  const rank = (w: PublicKey) => PDA.rank(season, w);
  for (const p of [A, B]) await send([await m.createProfile().accountsStrict({ player: p.publicKey, season: PDA.season(season), profile: rank(p.publicKey), previous: PDA.rank((season + 65535) % 65536, p.publicKey), systemProgram: TOKEN.systemProgram }).instruction()], [p]);
  const prof = async (w: PublicKey) => acct("rankedProfile").fetch(rank(w));
  const queueIx = async (p: Keypair, opponent: PublicKey | null) => {
    const me = await prof(p.publicKey), bucket = bucketOf(me.rating);
    const nonce = new BN(1).shln(63).or(new BN(season).shln(40)).or(new BN(me.nonce.toString()));
    return m.joinQueue(bucket, PublicKey.default).accountsStrict({
      player: p.publicKey, season: PDA.season(season), profile: rank(p.publicKey), queue: PDA.queue(season, bucket), below: PDA.queue(season, (bucket + 255) % 256), above: PDA.queue(season, bucket + 1),
      opponent: opponent && rank(opponent), arenaMatch: opponent && PDA.match(p.publicKey, nonce), systemProgram: TOKEN.systemProgram,
    }).remainingAccounts(chars((await loanerCards(p.publicKey)).map((c) => c.pk))).instruction();
  };
  await send([await queueIx(A, null)], [A], 1_400_000);
  assert.equal((await prof(A.publicKey)).queued, true);
  await send([await queueIx(B, A.publicKey)], [B], 1_400_000);
  const key: PublicKey = (await prof(B.publicKey)).activeMatch;
  assert.ok(key, "the second joiner is paired on the spot");
  assert.equal((await prof(A.publicKey)).queued, false);

  const done = await playMatch(key, [A, B]);
  assert.equal(done.ranked, true);
  const rated = await eventsOf(await send([await m.rateMatch().accountsStrict({ arenaMatch: key, profile0: rank(done.players[0]), profile1: rank(done.players[1]), leaderboard: PDA.leaderboard(season) }).instruction()], [admin], 600_000), "MatchRated");
  assert.equal(rated.length, 1);
  await fails(send([await m.rateMatch().accountsStrict({ arenaMatch: key, profile0: rank(done.players[0]), profile1: rank(done.players[1]), leaderboard: PDA.leaderboard(season) }).instruction()], [admin]), "AlreadyRated");
  await send([await m.closeMatch().accountsStrict({ arenaMatch: key, payer: done.payer, config: PDA.config, monoMint: PDA.monoMint, seasonVault: PDA.seasonVault, escrow: null, mono0: null, mono1: null, tokenProgram: TOKEN.tokenProgram })
    .remainingAccounts(chars(bringOf(done))).instruction()], [admin], 800_000);

  const [pa, pb] = [await prof(A.publicKey), await prof(B.publicKey)];
  assert.equal(pa.games, 1); assert.equal(pb.games, 1);
  assert.equal(pa.rating + pb.rating, 2_000, "one K per match, so rating is conserved");
  if (done.winner !== null) {
    const [w, l] = done.players[done.winner].equals(A.publicKey) ? [pa, pb] : [pb, pa];
    assert.ok(w.rating > 1_000 && l.rating < 1_000);
  } else assert.equal(pa.rating, pb.rating);
  const board = await acct("leaderboard").fetch(PDA.leaderboard(season));
  assert.ok(board.rows.length >= 2);
  console.log(`  ranked match: winner ${done.winner === null ? "draw" : done.winner}, ratings A ${pa.rating} B ${pb.rating}`);
});

test("a wallet claims a unique name, case-insensitively, and releasing it frees it for another wallet", async () => {
  const name = `t${randomBytes(4).toString("hex")}X`;
  const claimIx = (w: Keypair, n: string) => m.claimUsername(n).accountsStrict({ owner: w.publicKey, playerRecord: PDA.player(w.publicKey), username: PDA.username(n), nameOf: PDA.nameOf(w.publicKey), systemProgram: TOKEN.systemProgram }).instruction();
  const releaseIx = (w: Keypair, n: string) => m.releaseUsername().accountsStrict({ owner: w.publicKey, nameOf: PDA.nameOf(w.publicKey), username: PDA.username(n) }).instruction();
  await send([await claimIx(A, name)], [A]);
  const rec = await acct("username").fetch(PDA.username(name));
  assert.ok(rec.owner.equals(A.publicKey));
  assert.equal(rec.name, name, "the display keeps the typed casing");
  assert.equal((await acct("username").fetch(PDA.nameOf(A.publicKey))).name, name);
  await fails(send([await claimIx(B, name.toUpperCase())], [B]), "NameTaken");
  await fails(send([await claimIx(A, "second")], [A]), "AlreadyNamed");
  await fails(send([await claimIx(B, "admin")], [B]), "NameReserved");
  await fails(send([await claimIx(B, "_x_")], [B]), "BadName");
  await send([await releaseIx(A, name)], [A]);
  assert.equal(await exists(PDA.username(name)), false);
  await send([await claimIx(B, name.toLowerCase())], [B]);
  assert.ok((await acct("username").fetch(PDA.username(name))).owner.equals(B.publicKey));
  await send([await releaseIx(B, name.toLowerCase())], [B]);
});

test("the burners return their SOL to the admin", async () => {
  for (const p of [A, B]) {
    const left = await connection.getBalance(p.publicKey);
    if (left > 10_000) await send([SystemProgram.transfer({ fromPubkey: p.publicKey, toPubkey: admin.publicKey, lamports: left - 5_000 })], [p]);
  }
  assert.ok((await connection.getBalance(A.publicKey)) <= 5_000);
});
