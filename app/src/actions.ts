import { LAMPORTS_PER_SOL, PublicKey } from "@solana/web3.js";
import { createAssociatedTokenAccountIdempotentInstruction } from "@solana/spl-token";
import { PDA, TOKEN, UNIT, ata, bn, connection, finishedIn, program, send, type Battle, type Character, type Enemy, type Finished, type Listing, type Snapshot, type Wallet } from "./chain";
import { commitWith, revealWith } from "./randomness";

type Stage = (s: string) => void;
const m = program.methods as Record<string, (...args: any[]) => any>;
const monoOf = (k: PublicKey) => ata(k, PDA.monoMint);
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

/** Pull then reveal. Returns the new character's address. */
export async function pull(w: Wallet, stage: Stage): Promise<PublicKey> {
  const rnd = await commitWith(w, (r) => m.pull().accountsStrict({ player: w.publicKey, banner: PDA.banner(1), pull: PDA.pull(r), randomnessAccount: r, monoMint: PDA.monoMint, playerMono: monoOf(w.publicKey), tokenProgram: TOKEN.tokenProgram, systemProgram: TOKEN.systemProgram }).instruction(), stage);
  return reveal(w, PDA.pull(rnd), rnd, stage);
}

export async function reveal(w: Wallet, pullPk: PublicKey, rnd: PublicKey, stage: Stage): Promise<PublicKey> {
  const character = PDA.character(pullPk);
  const ix = await m.reveal().accountsStrict({ revealer: w.publicKey, puller: w.publicKey, banner: PDA.banner(1), pull: pullPk, randomnessAccount: rnd, character, systemProgram: TOKEN.systemProgram }).instruction();
  await revealWith(w, rnd, ix, stage);
  return character;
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
    await m.buy(l.price).accountsStrict({ buyer: w.publicKey, config: PDA.config, character: l.character.pk, listing: l.pk, seller: l.seller, buyerUsdc: ata(w.publicKey, c.usdcMint), sellerUsdc, treasury: c.treasury, tokenProgram: TOKEN.tokenProgram }).instruction(),
  ];
  return send(w, ixs);
}

const escrowOf = (b: PublicKey) => PDA.escrow(b);

export async function createChallenge(w: Wallet, c: Character, wager: number, target: PublicKey | null) {
  const battle = PDA.battle(c.pk);
  const ix = await m.createChallenge(bn(wager * UNIT), target).accountsStrict({ challenger: w.publicKey, config: PDA.config, character: c.pk, battle, escrow: escrowOf(battle), monoMint: PDA.monoMint, challengerMono: monoOf(w.publicKey), tokenProgram: TOKEN.tokenProgram, systemProgram: TOKEN.systemProgram }).instruction();
  return send(w, [ix]);
}

export async function cancelChallenge(w: Wallet, b: Battle) {
  const ix = await m.cancelChallenge().accountsStrict({ challenger: w.publicKey, config: PDA.config, battle: b.pk, escrow: escrowOf(b.pk), arenaVault: PDA.arenaVault, character: b.challengerChar, challengerMono: monoOf(w.publicKey), tokenProgram: TOKEN.tokenProgram }).instruction();
  return send(w, [ix]);
}

export async function acceptChallenge(w: Wallet, b: Battle, c: Character) {
  const ix = await m.acceptChallenge().accountsStrict({ accepter: w.publicKey, config: PDA.config, battle: b.pk, escrow: escrowOf(b.pk), challengerChar: b.challengerChar, character: c.pk, accepterMono: monoOf(w.publicKey), tokenProgram: TOKEN.tokenProgram }).instruction();
  return send(w, [ix]);
}

export const MOVES = ["Attack", "Special", "Guard"] as const;

export async function takeTurn(w: Wallet, b: Battle, move: number): Promise<Finished | null> {
  const ix = await m.takeTurn(move).accountsStrict({
    player: w.publicKey, config: PDA.config, battle: b.pk, escrow: escrowOf(b.pk), arenaVault: PDA.arenaVault,
    challengerChar: b.challengerChar, opponentChar: b.opponentChar, challengerMono: monoOf(b.challenger), opponentMono: monoOf(b.opponent),
    challenger: b.challenger, tokenProgram: TOKEN.tokenProgram,
  }).instruction();
  return finishedIn(await send(w, [ix]));
}

export async function startPve(w: Wallet, c: Character, e: Enemy, wager: number) {
  const battle = PDA.battle(c.pk);
  const ix = await m.startPve(bn(wager * UNIT)).accountsStrict({ player: w.publicKey, config: PDA.config, character: c.pk, enemy: e.pk, battle, escrow: escrowOf(battle), monoMint: PDA.monoMint, playerMono: monoOf(w.publicKey), tokenProgram: TOKEN.tokenProgram, systemProgram: TOKEN.systemProgram }).instruction();
  return send(w, [ix]);
}

/** One PvE round: commit the move with fresh randomness, then resolve it with the revealed value. */
export async function pveRound(w: Wallet, b: Battle, move: number, stage: Stage): Promise<Finished | null> {
  const rnd = await commitWith(w, (r) => m.commitPveTurn(move).accountsStrict({ player: w.publicKey, config: PDA.config, battle: b.pk, randomnessAccount: r }).instruction(), stage);
  return resolvePve(w, b, rnd, stage);
}

export async function resolvePve(w: Wallet, b: Battle, rnd: PublicKey, stage: Stage): Promise<Finished | null> {
  const ix = await m.resolvePveTurn().accountsStrict({ resolver: w.publicKey, config: PDA.config, battle: b.pk, randomnessAccount: rnd, escrow: escrowOf(b.pk), arenaVault: PDA.arenaVault, character: b.challengerChar, enemy: b.enemy, playerMono: monoOf(b.challenger), challenger: b.challenger, tokenProgram: TOKEN.tokenProgram }).instruction();
  return finishedIn(await revealWith(w, rnd, ix, stage));
}

export async function claimTimeout(w: Wallet, b: Battle): Promise<Finished | null> {
  const pvp = b.mode === "pvp";
  const ix = await m.claimTimeout().accountsStrict({
    claimer: w.publicKey, config: PDA.config, battle: b.pk, escrow: escrowOf(b.pk), arenaVault: PDA.arenaVault,
    challengerChar: b.challengerChar, challengerMono: monoOf(b.challenger),
    opponentChar: pvp ? b.opponentChar : null, opponentMono: pvp ? monoOf(b.opponent) : null,
    challenger: b.challenger, tokenProgram: TOKEN.tokenProgram,
  }).instruction();
  return finishedIn(await send(w, [ix]));
}
