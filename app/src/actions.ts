import { EventParser } from "@coral-xyz/anchor";
import { LAMPORTS_PER_SOL, type PublicKey } from "@solana/web3.js";
import { createAssociatedTokenAccountIdempotentInstruction } from "@solana/spl-token";
import { TOKEN, UNIT, ata, bn, connection, send, type Wallet } from "./chain";
import { commitWith, revealWith } from "./randomness";
import { BANNER_ID, PDA, program, type Battle, type Character, type Enemy, type Listing, type Snapshot } from "./v4";

const m = program.methods as Record<string, (...args: any[]) => any>;
const monoOf = (k: Wallet["publicKey"]) => ata(k, PDA.monoMint);
const cfg = (s: Snapshot) => { if (!s.config) throw new Error("Program is not initialized on this cluster."); return s.config; };

export async function airdrop(w: Wallet) {
  const sig = await connection.requestAirdrop(w.publicKey, LAMPORTS_PER_SOL);
  await connection.confirmTransaction(sig, "confirmed");
  return sig;
}

export async function register(w: Wallet) {
  const ix = await m.register().accountsStrict({ player: w.publicKey, config: PDA.config, playerRecord: PDA.player(w.publicKey), monoMint: PDA.monoMint, playerMono: monoOf(w.publicKey), ...TOKEN }).instruction();
  return send(w, [ix]);
}

export async function buyMono(w: Wallet, s: Snapshot, amount: number) {
  const c = cfg(s);
  const ix = await m.buyMono(bn(amount * UNIT)).accountsStrict({ player: w.publicKey, config: PDA.config, playerUsdc: ata(w.publicKey, c.usdcMint), treasury: c.treasury, monoMint: PDA.monoMint, playerMono: monoOf(w.publicKey), tokenProgram: TOKEN.tokenProgram }).instruction();
  return send(w, [ix]);
}

export async function list(w: Wallet, c: Character, priceUsdc: number) {
  const ix = await m.list(bn(priceUsdc * UNIT)).accountsStrict({ owner: w.publicKey, character: c.pk, listing: PDA.listing(c.pk), systemProgram: TOKEN.systemProgram }).instruction();
  return send(w, [ix]);
}

export async function cancelListing(w: Wallet, c: Character) {
  const ix = await m.cancel().accountsStrict({ seller: w.publicKey, character: c.pk, listing: PDA.listing(c.pk) }).instruction();
  return send(w, [ix]);
}

export async function buy(w: Wallet, s: Snapshot, l: Listing) {
  const c = cfg(s);
  const sellerUsdc = ata(l.seller, c.usdcMint);
  const ixs = [
    createAssociatedTokenAccountIdempotentInstruction(w.publicKey, sellerUsdc, l.seller, c.usdcMint),
    await m.buy(bn(l.price * UNIT)).accountsStrict({ buyer: w.publicKey, config: PDA.config, character: l.character.pk, listing: l.pk, seller: l.seller, buyerUsdc: ata(w.publicKey, c.usdcMint), sellerUsdc, treasury: c.treasury, tokenProgram: TOKEN.tokenProgram }).instruction(),
  ];
  return send(w, ixs);
}

export type PullResult = { pull: PublicKey; heroes: number[]; serials: number[] };

async function resultOf(sig: string): Promise<PullResult> {
  const tx = await connection.getTransaction(sig, { commitment: "confirmed", maxSupportedTransactionVersion: 0 });
  for (const ev of new EventParser(program.programId, program.coder).parseLogs(tx?.meta?.logMessages ?? [])) {
    if (ev.name.toLowerCase() === "pullrevealed") {
      const d = ev.data as any;
      return { pull: d.pull, heroes: d.heroes, serials: d.serials };
    }
  }
  throw new Error("The reveal went through but reported no heroes.");
}

const banner = () => PDA.banner(BANNER_ID);

/** Pull `count` (1 or 10) then reveal. */
export async function pull(w: Wallet, count: 1 | 10, stage: (s: string) => void): Promise<PullResult> {
  const rnd = await commitWith(w, (r) => m.pull(count).accountsStrict({ player: w.publicKey, banner: banner(), pity: PDA.pity(banner(), w.publicKey), pull: PDA.pull(r), randomnessAccount: r, monoMint: PDA.monoMint, playerMono: monoOf(w.publicKey), tokenProgram: TOKEN.tokenProgram, systemProgram: TOKEN.systemProgram }).instruction(), stage);
  return reveal(w, rnd, count, stage);
}

/** Reveals a committed pull; also the way to finish one a failed or interrupted `pull` left behind. */
export async function reveal(w: Wallet, rnd: PublicKey, count: number, stage: (s: string) => void): Promise<PullResult> {
  const pullPk = PDA.pull(rnd);
  const ix = await m.reveal().accountsStrict({ revealer: w.publicKey, puller: w.publicKey, banner: banner(), pity: PDA.pity(banner(), w.publicKey), pull: pullPk, randomnessAccount: rnd, systemProgram: TOKEN.systemProgram })
    .remainingAccounts(Array.from({ length: count }, (_, i) => ({ pubkey: PDA.character(pullPk, i), isWritable: true, isSigner: false }))).instruction();
  return resultOf(await revealWith(w, rnd, ix, stage));
}

/** Releases a pull the oracle never revealed (allowed after ABANDON_SLOTS; the MONO is not refunded). */
export async function abandon(w: Wallet, rnd: PublicKey) {
  const ix = await m.abandonPull().accountsStrict({ caller: w.publicKey, banner: banner(), pity: PDA.pity(banner(), w.publicKey), pull: PDA.pull(rnd), randomnessAccount: rnd }).instruction();
  return send(w, [ix]);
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
  const ix = await m.cancelChallenge().accountsStrict({ challenger: w.publicKey, config: PDA.config, battle: b.pk, escrow: PDA.escrow(b.pk), arenaVault: PDA.arenaVault, character: b.challengerChar, challengerMono: monoOf(w.publicKey), tokenProgram: TOKEN.tokenProgram }).instruction();
  return send(w, [ix]);
}

export async function acceptChallenge(w: Wallet, s: Snapshot, b: Battle, c: Character) {
  const ix = await m.acceptChallenge().accountsStrict({ accepter: w.publicKey, config: PDA.config, battle: b.pk, escrow: PDA.escrow(b.pk), challengerChar: b.challengerChar, challengerHero: heroOf(s, b.challengerChar), character: c.pk, hero: PDA.hero(c.heroId), accepterMono: monoOf(w.publicKey), tokenProgram: TOKEN.tokenProgram }).instruction();
  return send(w, [ix]);
}

export async function takeTurn(w: Wallet, s: Snapshot, b: Battle, move: MoveName): Promise<Finished | null> {
  const ix = await m.takeTurn(mv(move)).accountsStrict({
    player: w.publicKey, config: PDA.config, battle: b.pk, escrow: PDA.escrow(b.pk), arenaVault: PDA.arenaVault,
    challengerChar: b.challengerChar, opponentChar: b.opponentChar, challengerHero: heroOf(s, b.challengerChar), opponentHero: heroOf(s, b.opponentChar),
    challengerMono: monoOf(b.challenger), opponentMono: monoOf(b.opponent), challenger: b.challenger, tokenProgram: TOKEN.tokenProgram,
  }).instruction();
  return finishedIn(await send(w, [ix]));
}

export async function startPve(w: Wallet, c: Character, e: Enemy, wager: number) {
  const battle = PDA.battle(c.pk);
  const ix = await m.startPve(bn(wager * UNIT)).accountsStrict({ player: w.publicKey, config: PDA.config, character: c.pk, hero: PDA.hero(c.heroId), enemy: e.pk, enemyHero: PDA.hero(e.heroId), battle, escrow: PDA.escrow(battle), monoMint: PDA.monoMint, playerMono: monoOf(w.publicKey), tokenProgram: TOKEN.tokenProgram, systemProgram: TOKEN.systemProgram }).instruction();
  return send(w, [ix]);
}

/** One PvE round: commit the move with fresh randomness, then resolve it with the revealed value. */
export async function pveRound(w: Wallet, s: Snapshot, b: Battle, move: MoveName, stage: (s: string) => void): Promise<Finished | null> {
  const c = s.characters.get(b.challengerChar.toBase58())!;
  const rnd = await commitWith(w, (r) => m.commitPveTurn(mv(move)).accountsStrict({ player: w.publicKey, config: PDA.config, battle: b.pk, character: b.challengerChar, hero: PDA.hero(c.heroId), randomnessAccount: r }).instruction(), stage);
  return resolvePve(w, s, b, rnd, stage);
}

export async function resolvePve(w: Wallet, s: Snapshot, b: Battle, rnd: PublicKey, stage: (s: string) => void): Promise<Finished | null> {
  const e = s.enemies.find((x) => x.pk.equals(b.enemy))!;
  const c = s.characters.get(b.challengerChar.toBase58())!;
  const ix = await m.resolvePveTurn().accountsStrict({ resolver: w.publicKey, config: PDA.config, battle: b.pk, randomnessAccount: rnd, escrow: PDA.escrow(b.pk), arenaVault: PDA.arenaVault, character: b.challengerChar, hero: PDA.hero(c.heroId), enemy: e.pk, enemyHero: PDA.hero(e.heroId), playerMono: monoOf(b.challenger), challenger: b.challenger, tokenProgram: TOKEN.tokenProgram }).instruction();
  return finishedIn(await revealWith(w, rnd, ix, stage));
}

export async function claimTimeout(w: Wallet, b: Battle): Promise<Finished | null> {
  const pvp = b.mode === "pvp";
  const ix = await m.claimTimeout().accountsStrict({
    claimer: w.publicKey, config: PDA.config, battle: b.pk, escrow: PDA.escrow(b.pk), arenaVault: PDA.arenaVault,
    challengerChar: b.challengerChar, challengerMono: monoOf(b.challenger),
    opponentChar: pvp ? b.opponentChar : null, opponentMono: pvp ? monoOf(b.opponent) : null,
    challenger: b.challenger, tokenProgram: TOKEN.tokenProgram,
  }).instruction();
  return finishedIn(await send(w, [ix]));
}
