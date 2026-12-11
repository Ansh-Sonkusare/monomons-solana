import * as anchor from "@coral-xyz/anchor";
import BN from "bn.js";
import * as sb from "@switchboard-xyz/on-demand";
import {
  ComputeBudgetProgram, Connection, Keypair, PublicKey, SystemProgram, Transaction,
  TransactionInstruction, sendAndConfirmTransaction,
} from "@solana/web3.js";
import { TOKEN_PROGRAM_ID, ASSOCIATED_TOKEN_PROGRAM_ID, getAssociatedTokenAddressSync } from "@solana/spl-token";
import { readFileSync, writeFileSync, existsSync, mkdirSync } from "node:fs";
import { homedir } from "node:os";

export const RPC = process.env.RPC_URL ?? "https://api.devnet.solana.com";
export const connection = new Connection(RPC, "confirmed");
export const UNIT = 1_000_000n;

export function loadKeypair(path: string): Keypair {
  return Keypair.fromSecretKey(Uint8Array.from(JSON.parse(readFileSync(path, "utf8"))));
}

/** A keypair kept under .keys/, created on first use. */
export function localKeypair(name: string): Keypair {
  mkdirSync(".keys", { recursive: true });
  const path = `.keys/${name}.json`;
  if (!existsSync(path)) writeFileSync(path, JSON.stringify(Array.from(Keypair.generate().secretKey)));
  return loadKeypair(path);
}

export const admin = loadKeypair(process.env.ANCHOR_WALLET ?? `${homedir()}/.config/solana/id.json`);
const idl = JSON.parse(readFileSync(new URL("../../idl/monomons.json", import.meta.url), "utf8"));
const provider = new anchor.AnchorProvider(connection, new anchor.Wallet(admin), { commitment: "confirmed" });
export const program = new anchor.Program(idl, provider);
export const ID = program.programId;

const pda = (...seeds: (Buffer | Uint8Array)[]) => PublicKey.findProgramAddressSync(seeds, ID)[0];
const u64 = (n: number | bigint) => new BN(n.toString()).toArrayLike(Buffer, "le", 8);
export const PDA = {
  config: pda(Buffer.from("config")),
  monoMint: pda(Buffer.from("mono_mint")),
  arenaVault: pda(Buffer.from("arena_vault")),
  banner: (id: number) => pda(Buffer.from("banner"), u64(id)),
  player: (w: PublicKey) => pda(Buffer.from("player"), w.toBuffer()),
  pull: (rnd: PublicKey) => pda(Buffer.from("pull"), rnd.toBuffer()),
  character: (pull: PublicKey) => pda(Buffer.from("character"), pull.toBuffer()),
  listing: (c: PublicKey) => pda(Buffer.from("listing"), c.toBuffer()),
  enemy: (id: number) => pda(Buffer.from("enemy"), u64(id)),
  battle: (c: PublicKey) => pda(Buffer.from("battle"), c.toBuffer()),
  escrow: (b: PublicKey) => pda(Buffer.from("battle_escrow"), b.toBuffer()),
};
export const ata = (owner: PublicKey, mint: PublicKey) => getAssociatedTokenAddressSync(mint, owner);
export const programs = {
  tokenProgram: TOKEN_PROGRAM_ID,
  associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
  systemProgram: SystemProgram.programId,
};

export const explorer = (sig: string) => `https://explorer.solana.com/tx/${sig}?cluster=devnet`;

export async function send(ixs: TransactionInstruction[], signers: Keypair[], label: string): Promise<string> {
  const tx = new Transaction().add(ComputeBudgetProgram.setComputeUnitLimit({ units: 400_000 }), ...ixs);
  tx.feePayer = signers[0].publicKey;
  const sig = await sendAndConfirmTransaction(connection, tx, signers, { commitment: "confirmed" });
  console.log(`  ${label}: ${explorer(sig)}`);
  return sig;
}

export const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** Switchboard On-Demand on devnet. `admin` pays for and owns every randomness account. */
export async function switchboard() {
  const sbProgram = await sb.AnchorUtils.loadProgramFromConnection(connection, new anchor.Wallet(admin) as any);
  const queue = await sb.getDefaultDevnetQueue(RPC);
  return { sbProgram, queue: queue.pubkey };
}

export type SB = Awaited<ReturnType<typeof switchboard>>;

/**
 * Creates a randomness account, then commits it in the same transaction as `consume`
 * (pull or commit_pve_turn), which requires randomness seeded in the previous slot.
 */
export async function commitWith(s: SB, consume: (rnd: PublicKey) => Promise<TransactionInstruction>, signers: Keypair[], label: string) {
  const rngKp = Keypair.generate();
  const [randomness, createIx] = await sb.Randomness.create(s.sbProgram as any, rngKp, s.queue, admin.publicKey);
  await send([createIx], [admin, rngKp], "create randomness");
  const commitIx = await randomness.commitIx(s.queue, admin.publicKey);
  await send([commitIx, await consume(rngKp.publicKey)], dedupe([admin, ...signers]), label);
  return { randomness, key: rngKp.publicKey };
}

/** Asks the oracle to reveal, then runs `consume` (reveal or resolve_pve_turn) in the same transaction. */
export async function revealWith(randomness: sb.Randomness, consume: TransactionInstruction, signers: Keypair[], label: string) {
  let lastErr: unknown;
  for (let attempt = 0; attempt < 15; attempt++) {
    try {
      const revealIx = await randomness.revealIx(admin.publicKey);
      return await send([revealIx, consume], dedupe([admin, ...signers]), label);
    } catch (e) {
      lastErr = e;
      await sleep(2_000);
    }
  }
  throw lastErr;
}

function dedupe(ks: Keypair[]) {
  const seen = new Set<string>();
  return ks.filter((k) => !seen.has(k.publicKey.toBase58()) && seen.add(k.publicKey.toBase58()));
}

export function saveDeployment(d: object) {
  writeFileSync("deployment.json", JSON.stringify(d, null, 2));
}
export function loadDeployment(): { usdcMint: string; treasury: string } {
  return JSON.parse(readFileSync("deployment.json", "utf8"));
}
