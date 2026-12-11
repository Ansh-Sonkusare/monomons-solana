import { Keypair, LAMPORTS_PER_SOL, type PublicKey } from "@solana/web3.js";
import { createAssociatedTokenAccountIdempotentInstruction } from "@solana/spl-token";
import { TOKEN, UNIT, ata, bn, connection, describeError, send, type Wallet } from "./chain";
import { BANNER_ID, PDA, SLOT_HASHES, program, type Character, type Listing, type Snapshot } from "./v4";

const m = program.methods as Record<string, (...args: any[]) => any>;
const monoOf = (k: Wallet["publicKey"]) => ata(k, PDA.monoMint);
const cfg = (s: Snapshot) => { if (!s.config) throw new Error("Program is not initialized on this cluster."); return s.config; };

export async function airdrop(w: Wallet) {
  const sig = await connection.requestAirdrop(w.publicKey, LAMPORTS_PER_SOL);
  await connection.confirmTransaction(sig, "confirmed");
  return sig;
}

/** Also creates the three loaner heroes when the admin has set them. */
export async function register(w: Wallet, s: Snapshot) {
  const loaners = cfg(s).loaners ? [0, 1, 2].map((i) => ({ pubkey: PDA.loaner(w.publicKey, i), isWritable: true, isSigner: false })) : [];
  const ix = await m.register().accountsStrict({ player: w.publicKey, config: PDA.config, playerRecord: PDA.player(w.publicKey), monoMint: PDA.monoMint, playerMono: monoOf(w.publicKey), ...TOKEN }).remainingAccounts(loaners).instruction();
  return send(w, [ix]);
}

type Stage = (msg: string) => void;
const acc = program.account as Record<string, any>;

async function waitPast(slot: number, stage: Stage) {
  stage("Waiting for the target slot");
  while ((await connection.getSlot("confirmed")) <= slot) await new Promise((r) => setTimeout(r, 400));
}

/** A SlotHashes pull of `count` (1 or 10) on banner 1, then the reveal. Returns the pull PDA. */
export async function pull(w: Wallet, count: 1 | 10, stage: Stage = () => {}): Promise<PublicKey> {
  const key = Keypair.generate().publicKey;
  const banner = PDA.banner(BANNER_ID);
  stage("Pulling");
  await send(w, [await m.pull(count).accountsStrict({ player: w.publicKey, config: PDA.config, banner, pity: PDA.pity(banner, w.publicKey), pull: PDA.pull(key), randomnessAccount: key, monoMint: PDA.monoMint, playerMono: monoOf(w.publicKey), tokenProgram: TOKEN.tokenProgram, systemProgram: TOKEN.systemProgram }).instruction()]);
  await reveal(w, PDA.pull(key), stage);
  return PDA.pull(key);
}

/** Anyone may reveal; the heroes go to the puller. A skipped target slot is re-rolled and retried, so the player never notices. A pull whose hash has left the sysvar is forfeited instead. */
export async function reveal(w: Wallet, pullPk: PublicKey, stage: Stage = () => {}): Promise<void> {
  for (let attempt = 0; attempt < 5; attempt++) {
    const p = await acc.pull.fetch(pullPk);
    if (p.revealed) return;
    await waitPast(Number(p.targetSlot), stage);
    const chars = Array.from({ length: p.count }, (_, i) => ({ pubkey: PDA.character(pullPk, i), isWritable: true, isSigner: false }));
    const ix = await m.reveal().accountsStrict({ revealer: w.publicKey, puller: p.player, banner: p.banner, pity: PDA.pity(p.banner, p.player), pull: pullPk, randomnessAccount: p.randomness, systemProgram: TOKEN.systemProgram, slotHashes: SLOT_HASHES }).remainingAccounts(chars).instruction();
    stage("Revealing");
    try {
      await send(w, [ix]);
      return;
    } catch (e) {
      const msg = describeError(e);
      if (/TargetSkipped/.test(msg)) {
        stage("Rolling again");
        await send(w, [await m.rerollPull().accountsStrict({ pull: pullPk, slotHashes: SLOT_HASHES }).instruction()]);
        continue;
      }
      if (!/RandomnessExpired/.test(msg)) throw e;
      stage("Forfeiting the expired pull");
      await send(w, [await m.forfeitPull().accountsStrict({ pull: pullPk, player: p.player, banner: p.banner, pity: PDA.pity(p.banner, p.player), slotHashes: SLOT_HASHES }).instruction()]);
      throw new Error("This pull expired before it was revealed, so it was forfeited. The MONO stays burned.");
    }
  }
  throw new Error("The target slot was skipped repeatedly; try Reveal again.");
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
