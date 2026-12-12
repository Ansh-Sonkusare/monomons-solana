import { EventParser } from "@coral-xyz/anchor";
import { Keypair, LAMPORTS_PER_SOL, type PublicKey } from "@solana/web3.js";
import { TOKEN, UNIT, ata, bn, connection, describeError, send, type Wallet } from "./chain";
import { createAssociatedTokenAccountIdempotentInstruction, createMintToInstruction } from "@solana/spl-token";
import faucetKey from "../../keys/devnet/usdc-faucet.json";
import { PDA, SLOT_HASHES, program, type Battle, type Character, type Enemy, type Listing, type Snapshot } from "./v4";

const m = program.methods as Record<string, (...args: any[]) => any>;
const monoOf = (k: Wallet["publicKey"]) => ata(k, PDA.monoMint);
const cfg = (s: Snapshot) => { if (!s.config) throw new Error("Program is not initialized on this cluster."); return s.config; };

export async function airdrop(w: Wallet) {
  const sig = await connection.requestAirdrop(w.publicKey, LAMPORTS_PER_SOL);
  await connection.confirmTransaction(sig, "confirmed");
  return sig;
}

export const FAUCET_USDC = 50;
/** Devnet and local only: mints test USDC to the wallet. The faucet key is the test mint's authority and is public on purpose; the token is worthless. The wallet pays the fee and signs as usual. */
export async function faucetUsdc(w: Wallet, s: Snapshot) {
  const mint = cfg(s).usdcMint;
  const faucet = Keypair.fromSecretKey(Uint8Array.from(faucetKey));
  const to = ata(w.publicKey, mint);
  return send(w, [
    createAssociatedTokenAccountIdempotentInstruction(w.publicKey, to, w.publicKey, mint),
    createMintToInstruction(mint, to, faucet.publicKey, FAUCET_USDC * UNIT),
  ], [faucet]);
}

/** Also creates the three loaner heroes when the admin has set them. */
export async function register(w: Wallet, s: Snapshot) {
  const loaners = cfg(s).loaners ? [0, 1, 2].map((i) => ({ pubkey: PDA.loaner(w.publicKey, i), isWritable: true, isSigner: false })) : [];
  const ix = await m.register().accountsStrict({ player: w.publicKey, config: PDA.config, playerRecord: PDA.player(w.publicKey), monoMint: PDA.monoMint, playerMono: monoOf(w.publicKey), ...TOKEN }).remainingAccounts(loaners).instruction();
  return send(w, [ix]);
}

/** The program's naming rules, so the Wallet card can explain a refusal before sending. */
const RESERVED = ["admin", "monomons", "mod", "moderator", "support", "system", "official", "staff", "team", "root"];
export function nameProblem(name: string): string | null {
  if (!/^[A-Za-z0-9_]{3,16}$/.test(name)) return "3 to 16 letters, digits or _";
  if (name.startsWith("_") || name.endsWith("_")) return "Can't start or end with _";
  if (RESERVED.includes(name.toLowerCase())) return "Reserved";
  return null;
}

/** The wallet's own signature on this transaction is the proof it owns the name. */
export async function claimUsername(w: Wallet, name: string) {
  return send(w, [await m.claimUsername(name).accountsStrict({ owner: w.publicKey, playerRecord: PDA.player(w.publicKey), username: PDA.username(name), nameOf: PDA.nameOf(w.publicKey), systemProgram: TOKEN.systemProgram }).instruction()]);
}

export async function releaseUsername(w: Wallet, name: string) {
  return send(w, [await m.releaseUsername().accountsStrict({ owner: w.publicKey, nameOf: PDA.nameOf(w.publicKey), username: PDA.username(name) }).instruction()]);
}

type Stage = (msg: string) => void;
const acc = program.account as Record<string, any>;

async function waitPast(slot: number, stage: Stage) {
  stage("Waiting for the target slot");
  while ((await connection.getSlot("confirmed")) <= slot) await new Promise((r) => setTimeout(r, 400));
}

type PullAccounts = { player: PublicKey; banner: PublicKey; randomness: PublicKey; count: number };
const revealIx = (revealer: PublicKey, pullPk: PublicKey, p: PullAccounts) => m.reveal().accountsStrict({ revealer, puller: p.player, banner: p.banner, pity: PDA.pity(p.banner, p.player), pull: pullPk, randomnessAccount: p.randomness, systemProgram: TOKEN.systemProgram, slotHashes: SLOT_HASHES })
  .remainingAccounts(Array.from({ length: p.count }, (_, i) => ({ pubkey: PDA.character(pullPk, i), isWritable: true, isSigner: false }))).instruction();

export type Currency = "mono" | "stardust";
/** A SlotHashes summon of `count` (1 or 10) on a banner, paid in MONO (burned) or Stardust, then the reveal. */
export async function pull(w: Wallet, bannerId: number, count: 1 | 10, pay: Currency, stage: Stage = () => {}): Promise<PullResult> {
  const key = Keypair.generate().publicKey;
  const banner = PDA.banner(bannerId);
  const pullPk = PDA.pull(key);
  stage("Summoning");
  const pullIx = await m.pull(count, { [pay]: {} }).accountsStrict({ player: w.publicKey, config: PDA.config, playerRecord: PDA.player(w.publicKey), banner, pity: PDA.pity(banner, w.publicKey), pull: pullPk, randomnessAccount: key, monoMint: PDA.monoMint, playerMono: monoOf(w.publicKey), tokenProgram: TOKEN.tokenProgram, systemProgram: TOKEN.systemProgram }).instruction();
  // The reveal is signed after the summon lands: presigning it made Phantom simulate against a pull account that did not exist yet and warn that it may fail.
  await send(w, [pullIx]);
  return reveal(w, pullPk, stage);
}

/** Anyone may reveal; the heroes go to the puller. A skipped target slot is re-rolled and retried, so the player never notices. A pull whose hash has left the sysvar is forfeited instead. `presigned` is a reveal the wallet already approved: it is tried first, and any failure falls back to a fresh signature. */
export async function reveal(w: Wallet, pullPk: PublicKey, stage: Stage = () => {}, presigned?: () => Promise<string>): Promise<PullResult> {
  for (let attempt = 0; attempt < 5; attempt++) {
    const p = await acc.pull.fetch(pullPk);
    if (p.revealed) throw new Error("This summon was already revealed.");
    await waitPast(Number(p.targetSlot), stage);
    stage("Revealing");
    try {
      if (presigned && attempt === 0) {
        const approved = presigned;
        presigned = undefined;
        try { return await resultOf(await approved()); } catch (e) {
          if (/RandomnessNotReady|TargetSkipped|RandomnessExpired/.test(describeError(e))) throw e;
        }
      }
      return resultOf(await send(w, [await revealIx(w.publicKey, pullPk, p)]));
    } catch (e) {
      const msg = describeError(e);
      if (/RandomnessNotReady/.test(msg)) {
        // The block after a skipped target slot has not landed yet.
        await waitPast((await connection.getSlot("confirmed")) + 1, stage);
        continue;
      }
      if (/TargetSkipped/.test(msg)) {
        stage("Rolling again");
        await send(w, [await m.rerollPull().accountsStrict({ pull: pullPk, slotHashes: SLOT_HASHES }).instruction()]);
        continue;
      }
      if (!/RandomnessExpired/.test(msg)) throw e;
      stage("Forfeiting the expired pull");
      await send(w, [await m.forfeitPull().accountsStrict({ pull: pullPk, player: p.player, banner: p.banner, pity: PDA.pity(p.banner, p.player), slotHashes: SLOT_HASHES }).instruction()]);
      throw new Error("This summon expired before it was revealed, so it was forfeited. The MONO stays burned.");
    }
  }
  throw new Error("The target slot was skipped repeatedly; try Reveal again.");
}

export async function buyMono(w: Wallet, s: Snapshot, amount: number) {
  const c = cfg(s);
  const ix = await m.buyMono(bn(amount * UNIT)).accountsStrict({ player: w.publicKey, config: PDA.config, playerUsdc: ata(w.publicKey, c.usdcMint), treasury: c.treasury, monoMint: PDA.monoMint, playerMono: monoOf(w.publicKey), tokenProgram: TOKEN.tokenProgram }).instruction();
  return send(w, [ix]);
}

/** 200 Stardust once per 30-day period. */
export async function claimMissions(w: Wallet) {
  return send(w, [await m.claimMissions().accountsStrict({ player: w.publicKey, config: PDA.config, playerRecord: PDA.player(w.publicKey) }).instruction()]);
}

/** Burns `dup` for shards; `keep` is another copy of the same hero that proves it is a duplicate. */
export async function fuse(w: Wallet, keep: Character, dup: Character) {
  return send(w, [await m.fuse().accountsStrict({ owner: w.publicKey, config: PDA.config, playerRecord: PDA.player(w.publicKey), keep: keep.pk, dup: dup.pk, banner: dup.banner }).instruction()]);
}

/** Burns the cosmetic's MONO price, or spends its shards, and marks it owned in the wallet's wardrobe. */
export async function buyCosmetic(w: Wallet, id: number, withShards: boolean) {
  return send(w, [await m.buyCosmetic(withShards).accountsStrict({ player: w.publicKey, cosmetic: PDA.cosmetic(id), playerRecord: PDA.player(w.publicKey), wardrobe: PDA.wardrobe(w.publicKey), monoMint: PDA.monoMint, playerMono: monoOf(w.publicKey), tokenProgram: TOKEN.tokenProgram, systemProgram: TOKEN.systemProgram }).instruction()]);
}

export async function list(w: Wallet, c: Character, priceMono: number) {
  const ix = await m.list(bn(priceMono * UNIT)).accountsStrict({ owner: w.publicKey, character: c.pk, listing: PDA.listing(c.pk), systemProgram: TOKEN.systemProgram }).instruction();
  return send(w, [ix]);
}

export async function cancelListing(w: Wallet, c: Character) {
  const ix = await m.cancel().accountsStrict({ seller: w.publicKey, character: c.pk, listing: PDA.listing(c.pk) }).instruction();
  return send(w, [ix]);
}

/** The fee lands in the season vault; the seller's MONO ATA exists because every player registers. */
export async function buy(w: Wallet, l: Listing) {
  const ix = await m.buy(bn(l.price * UNIT)).accountsStrict({ buyer: w.publicKey, config: PDA.config, character: l.character.pk, listing: l.pk, seller: l.seller, monoMint: PDA.monoMint, buyerMono: monoOf(w.publicKey), sellerMono: monoOf(l.seller), seasonVault: PDA.seasonVault, tokenProgram: TOKEN.tokenProgram }).instruction();
  return send(w, [ix]);
}

export type PullResult = { pull: PublicKey; heroes: number[]; serials: number[]; soulbound: boolean };

/** The PullRevealed event in a confirmed reveal transaction. */
async function resultOf(sig: string): Promise<PullResult> {
  const tx = await connection.getTransaction(sig, { commitment: "confirmed", maxSupportedTransactionVersion: 0 });
  for (const ev of new EventParser(program.programId, program.coder).parseLogs(tx?.meta?.logMessages ?? [])) {
    if (ev.name.toLowerCase() === "pullrevealed") {
      const d = ev.data as any;
      const { soulbound } = await (program.account as any).pull.fetch(d.pull, "confirmed");
      return { pull: d.pull, heroes: d.heroes, serials: d.serials, soulbound };
    }
  }
  throw new Error("The reveal went through but reported no heroes.");
}

// ---------- battles ----------
export const MOVES = ["Basic", "Skill", "Burst", "Guard"] as const;
export type MoveName = (typeof MOVES)[number];
const mv = (name: MoveName) => ({ [name.toLowerCase()]: {} });
export type Finished = { winner: number; turns: number; payout: number };

const heroOf = (s: Snapshot, c: PublicKey) => {
  const hero = s.characters.get(c.toBase58())?.heroId;
  if (hero === undefined) throw new Error("Unknown character.");
  return PDA.hero(hero);
};

/** The BattleFinished event in a confirmed transaction, if it settled a battle. */
async function finishedIn(sig: string): Promise<Finished | null> {
  const tx = await connection.getTransaction(sig, { commitment: "confirmed", maxSupportedTransactionVersion: 0 });
  for (const ev of new EventParser(program.programId, program.coder).parseLogs(tx?.meta?.logMessages ?? [])) {
    if (ev.name.toLowerCase() === "battlefinished") {
      const d = ev.data as any;
      return { winner: d.winner, turns: d.turns, payout: Number(d.payout) / UNIT };
    }
  }
  return null;
}

export async function createChallenge(w: Wallet, c: Character, wager: number, target: PublicKey | null) {
  const battle = PDA.battle(c.pk);
  const ix = await m.createChallenge(bn(wager * UNIT), target).accountsStrict({ challenger: w.publicKey, config: PDA.config, character: c.pk, battle, escrow: PDA.escrow(battle), monoMint: PDA.monoMint, challengerMono: monoOf(w.publicKey), tokenProgram: TOKEN.tokenProgram, systemProgram: TOKEN.systemProgram }).instruction();
  return send(w, [ix]);
}

export async function cancelChallenge(w: Wallet, b: Battle) {
  const ix = await m.cancelChallenge().accountsStrict({ challenger: w.publicKey, config: PDA.config, battle: b.pk, escrow: PDA.escrow(b.pk), monoMint: PDA.monoMint, seasonVault: PDA.seasonVault, character: b.challengerChar, challengerMono: monoOf(w.publicKey), tokenProgram: TOKEN.tokenProgram }).instruction();
  return send(w, [ix]);
}

export async function acceptChallenge(w: Wallet, s: Snapshot, b: Battle, c: Character) {
  const ix = await m.acceptChallenge().accountsStrict({ accepter: w.publicKey, config: PDA.config, battle: b.pk, escrow: PDA.escrow(b.pk), challengerChar: b.challengerChar, challengerHero: heroOf(s, b.challengerChar), character: c.pk, hero: PDA.hero(c.heroId), accepterMono: monoOf(w.publicKey), tokenProgram: TOKEN.tokenProgram }).instruction();
  return send(w, [ix]);
}

export async function takeTurn(w: Wallet, s: Snapshot, b: Battle, move: MoveName): Promise<Finished | null> {
  const ix = await m.takeTurn(mv(move)).accountsStrict({
    player: w.publicKey, config: PDA.config, battle: b.pk, escrow: PDA.escrow(b.pk), monoMint: PDA.monoMint, seasonVault: PDA.seasonVault,
    challengerChar: b.challengerChar, opponentChar: b.opponentChar, challengerHero: heroOf(s, b.challengerChar), opponentHero: heroOf(s, b.opponentChar),
    challengerMono: monoOf(b.challenger), opponentMono: monoOf(b.opponent), challenger: b.challenger, tokenProgram: TOKEN.tokenProgram,
  }).instruction();
  return finishedIn(await send(w, [ix]));
}

/** PvE is never staked: a win pays the enemy's Stardust, up to the monthly cap. */
export async function startPve(w: Wallet, c: Character, e: Enemy) {
  const ix = await m.startPve().accountsStrict({ player: w.publicKey, config: PDA.config, playerRecord: PDA.player(w.publicKey), character: c.pk, hero: PDA.hero(c.heroId), enemy: e.pk, enemyHero: PDA.hero(e.heroId), battle: PDA.battle(c.pk), systemProgram: TOKEN.systemProgram }).instruction();
  return send(w, [ix]);
}

/** One PvE round: commit the move against a SlotHashes target slot, then resolve it once that slot has passed. */
export async function pveRound(w: Wallet, s: Snapshot, b: Battle, move: MoveName, stage: Stage): Promise<Finished | null> {
  const c = s.characters.get(b.challengerChar.toBase58())!;
  stage("Committing");
  await send(w, [await m.commitPveTurn(mv(move)).accountsStrict({ player: w.publicKey, config: PDA.config, battle: b.pk, character: b.challengerChar, hero: PDA.hero(c.heroId) }).instruction()]);
  return resolvePve(w, s, b, stage);
}

/** Resolves the committed PvE round; also the way to finish one an interrupted `pveRound` left behind. */
export async function resolvePve(w: Wallet, s: Snapshot, b: Battle, stage: Stage): Promise<Finished | null> {
  const e = s.enemies.find((x) => x.pk.equals(b.enemy))!;
  const c = s.characters.get(b.challengerChar.toBase58())!;
  const battle = await acc.battle.fetch(b.pk);
  await waitPast(Number(battle.pendingTargetSlot), stage);
  const ix = await m.resolvePveTurn().accountsStrict({ resolver: w.publicKey, config: PDA.config, battle: b.pk, slotHashes: SLOT_HASHES, playerRecord: PDA.player(b.challenger), character: b.challengerChar, hero: PDA.hero(c.heroId), enemy: e.pk, enemyHero: PDA.hero(e.heroId), challenger: b.challenger }).instruction();
  for (let attempt = 0; ; attempt++) {
    stage("Resolving");
    try {
      return finishedIn(await send(w, [ix]));
    } catch (e) {
      // A skipped target resolves from the next produced slot, which may not have landed yet.
      if (attempt >= 5 || !/RandomnessNotReady/.test(describeError(e))) throw e;
      await waitPast((await connection.getSlot("confirmed")) + 1, stage);
    }
  }
}

export async function claimTimeout(w: Wallet, b: Battle): Promise<Finished | null> {
  const pvp = b.mode === "pvp";
  const ix = await m.claimTimeout().accountsStrict({
    claimer: w.publicKey, config: PDA.config, battle: b.pk, escrow: pvp ? PDA.escrow(b.pk) : null, monoMint: PDA.monoMint, seasonVault: PDA.seasonVault,
    challengerChar: b.challengerChar, challengerMono: pvp ? monoOf(b.challenger) : null,
    opponentChar: pvp ? b.opponentChar : null, opponentMono: pvp ? monoOf(b.opponent) : null,
    challenger: b.challenger, tokenProgram: TOKEN.tokenProgram,
  }).instruction();
  return finishedIn(await send(w, [ix]));
}
