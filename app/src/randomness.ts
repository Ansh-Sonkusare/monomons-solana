// Switchboard On-Demand from the browser. Every randomness account is paid for by the player.
// This is the app's one randomness boundary: when v4 swaps to a SlotHashes source, only this file changes.
import { Keypair, PublicKey, TransactionInstruction } from "@solana/web3.js";
import { RPC, connection, send, type Wallet } from "./chain";

type Ctx = { sb: typeof import("@switchboard-xyz/on-demand"); program: any; queue: PublicKey };
let ctx: Promise<Ctx> | null = null;

function switchboard(w: Wallet): Promise<Ctx> {
  ctx ??= (async () => {
    if (/127\.0\.0\.1|localhost/.test(RPC)) throw new Error("This chain has no Switchboard oracle, so pulls and reveals cannot run here.");
    const sb = await import("@switchboard-xyz/on-demand");
    const anchorWallet = { publicKey: w.publicKey, signTransaction: w.signTransaction, signAllTransactions: async (t: any[]) => Promise.all(t.map(w.signTransaction)) };
    const program = await sb.AnchorUtils.loadProgramFromConnection(connection, anchorWallet as any);
    const queue = await sb.getDefaultDevnetQueue(RPC);
    return { sb, program, queue: queue.pubkey };
  })().catch((e) => { ctx = null; throw e; });
  return ctx;
}

/**
 * Creates a randomness account, then commits it in the same transaction as `consume`
 * (pull or commit_pve_turn), which needs randomness seeded in the previous slot.
 */
export async function commitWith(w: Wallet, consume: (rnd: PublicKey) => Promise<TransactionInstruction>, stage: (s: string) => void): Promise<PublicKey> {
  const s = await switchboard(w);
  const kp = Keypair.generate();
  stage("Creating randomness account");
  const [randomness, createIx] = await s.sb.Randomness.create(s.program, kp, s.queue, w.publicKey);
  await send(w, [createIx], [kp]);
  stage("Committing");
  const commitIx = await randomness.commitIx(s.queue, w.publicKey);
  await send(w, [commitIx, await consume(kp.publicKey)]);
  return kp.publicKey;
}

/** Asks the oracle to reveal, then runs `consume` (reveal or resolve_pve_turn) in the same transaction. Retries while the oracle catches up. */
export async function revealWith(w: Wallet, rnd: PublicKey, consume: TransactionInstruction, stage: (s: string) => void): Promise<string> {
  const s = await switchboard(w);
  const randomness = new s.sb.Randomness(s.program, rnd);
  let last: unknown;
  for (let attempt = 1; attempt <= 15; attempt++) {
    stage(attempt === 1 ? "Waiting for the oracle" : `Waiting for the oracle (try ${attempt})`);
    let revealIx: TransactionInstruction;
    try {
      revealIx = await randomness.revealIx(w.publicKey);
    } catch (e) {
      last = e;
      await new Promise((r) => setTimeout(r, 2_000));
      continue;
    }
    stage("Revealing");
    return send(w, [revealIx, consume]);
  }
  throw last;
}
