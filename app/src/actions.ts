import { LAMPORTS_PER_SOL } from "@solana/web3.js";
import { createAssociatedTokenAccountIdempotentInstruction } from "@solana/spl-token";
import { TOKEN, UNIT, ata, bn, connection, send, type Wallet } from "./chain";
import { PDA, program, type Character, type Listing, type Snapshot } from "./v4";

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
