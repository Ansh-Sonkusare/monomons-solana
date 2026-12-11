import { EventParser } from "@coral-xyz/anchor";
import { LAMPORTS_PER_SOL, type PublicKey } from "@solana/web3.js";
import { createAssociatedTokenAccountIdempotentInstruction } from "@solana/spl-token";
import { TOKEN, UNIT, ata, bn, connection, send, type Wallet } from "./chain";
import { commitWith, revealWith } from "./randomness";
import { BANNER_ID, PDA, program, type Character, type Listing, type Snapshot } from "./v4";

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
