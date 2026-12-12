// Shared by setup.ts and tests/suite.test.ts. RPC_URL, PROGRAM_ID and ANCHOR_WALLET (the admin keypair) pick the target.
import * as anchor from "@coral-xyz/anchor";
import BN from "bn.js";
import {
  ComputeBudgetProgram, Connection, Keypair, PublicKey, SystemProgram, Transaction, TransactionInstruction,
  sendAndConfirmTransaction,
} from "@solana/web3.js";
import { ASSOCIATED_TOKEN_PROGRAM_ID, TOKEN_PROGRAM_ID, getAssociatedTokenAddressSync } from "@solana/spl-token";
import { readFileSync } from "node:fs";
import { homedir } from "node:os";

export const RPC = process.env.RPC_URL ?? "https://api.devnet.solana.com";
// Public RPCs rate-limit bursts with HTTP 429. Space requests out and retry 429s with backoff, so the suite measures the program, not the RPC.
const GAP_MS = Number(process.env.RPC_GAP_MS ?? (RPC.includes("api.devnet.solana.com") ? 150 : 0));
let nextSlot = 0;
const pause = (ms: number) => new Promise((r) => setTimeout(r, ms));
const politeFetch: typeof fetch = async (input, init) => {
  for (let attempt = 0; ; attempt++) {
    const wait = nextSlot - Date.now();
    nextSlot = Math.max(nextSlot, Date.now()) + GAP_MS;
    if (wait > 0) await pause(wait);
    const res = await fetch(input, init);
    if (res.status !== 429 || attempt >= 12) return res;
    await pause(Math.min(500 * 2 ** attempt, 15_000));
  }
};
export const connection = new Connection(RPC, { commitment: "confirmed", fetch: politeFetch, disableRetryOnRateLimit: true });
export const UNIT = 1_000_000n;

export const loadKeypair = (path: string) => Keypair.fromSecretKey(Uint8Array.from(JSON.parse(readFileSync(path, "utf8"))));
export const admin = loadKeypair(process.env.ANCHOR_WALLET ?? `${homedir()}/.config/solana/id.json`);

export const idl = JSON.parse(readFileSync(new URL("../../idl/monomons-v4.json", import.meta.url), "utf8"));
if (process.env.PROGRAM_ID) idl.address = process.env.PROGRAM_ID;
export const program = new anchor.Program(structuredClone(idl), new anchor.AnchorProvider(connection, new anchor.Wallet(admin), { commitment: "confirmed" }));
export const ID = program.programId;
export const m = program.methods as Record<string, (...args: any[]) => any>;
export const acct = (name: string): any => (program.account as Record<string, any>)[name];

const pda = (...seeds: (Buffer | Uint8Array)[]) => PublicKey.findProgramAddressSync(seeds, ID)[0];
const u64 = (n: number | bigint | BN) => new BN(n.toString()).toArrayLike(Buffer, "le", 8);
const u16 = (n: number) => new BN(n).toArrayLike(Buffer, "le", 2);
const s = (x: string) => Buffer.from(x);
export const PDA = {
  config: pda(s("config")),
  monoMint: pda(s("mono_mint")),
  seasonVault: pda(s("season_vault")),
  hero: (id: number) => pda(s("hero"), u16(id)),
  banner: (id: number) => pda(s("banner"), u64(id)),
  enemy: (id: number) => pda(s("enemy"), u64(id)),
  cosmetic: (id: number) => pda(s("cosmetic"), Uint8Array.of(id)),
  player: (w: PublicKey) => pda(s("player"), w.toBuffer()),
  pity: (banner: PublicKey, w: PublicKey) => pda(s("pity"), banner.toBuffer(), w.toBuffer()),
  pull: (key: PublicKey) => pda(s("pull"), key.toBuffer()),
  character: (pull: PublicKey, i: number) => pda(s("character"), pull.toBuffer(), Uint8Array.of(i)),
  loaner: (w: PublicKey, i: number) => pda(s("loaner"), w.toBuffer(), Uint8Array.of(i)),
  listing: (c: PublicKey) => pda(s("listing"), c.toBuffer()),
  battle: (c: PublicKey) => pda(s("battle"), c.toBuffer()),
  match: (creator: PublicKey, nonce: BN) => pda(s("match"), creator.toBuffer(), u64(nonce)),
  matchEscrow: (match: PublicKey) => pda(s("match_escrow"), match.toBuffer()),
  season: (id: number) => pda(s("season"), u16(id)),
  leaderboard: (id: number) => pda(s("leaderboard"), u16(id)),
  rank: (id: number, w: PublicKey) => pda(s("rank"), u16(id), w.toBuffer()),
  queue: (id: number, bucket: number) => pda(s("queue"), u16(id), Uint8Array.of(bucket)),
  username: (name: string) => pda(s("username"), s(name.toLowerCase())),
  nameOf: (w: PublicKey) => pda(s("name_of"), w.toBuffer()),
};
export const SLOT_HASHES = new PublicKey("SysvarS1otHashes111111111111111111111111111");
export const TOKEN = { tokenProgram: TOKEN_PROGRAM_ID, associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID, systemProgram: SystemProgram.programId };
export const ata = (owner: PublicKey, mint: PublicKey) => getAssociatedTokenAddressSync(mint, owner, true);
export const bn = (n: number | bigint) => new BN(n.toString());
export const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** The random compute limit keeps a repeated instruction from becoming a byte-identical, deduplicated transaction. */
export async function send(ixs: TransactionInstruction[], signers: Keypair[], units = 400_000): Promise<string> {
  const tx = new Transaction().add(ComputeBudgetProgram.setComputeUnitLimit({ units: units - Math.floor(Math.random() * 5_000) }), ...ixs);
  tx.feePayer = signers[0].publicKey;
  return sendAndConfirmTransaction(connection, tx, signers, { commitment: "confirmed" });
}

const ERROR_NAMES = new Map<number, string>((idl.errors as { code: number; name: string }[]).map((e) => [e.code, e.name]));
/** The program error name in a failed send, or the first line of the message. */
export function errorName(e: any): string {
  const text = [e?.message, ...(e?.logs ?? e?.transactionLogs ?? [])].join("\n");
  const named = /Error Code: (\w+)\./.exec(text);
  if (named) return named[1];
  const custom = /custom program error: 0x([0-9a-f]+)/.exec(text) ?? /"Custom":(\d+)/.exec(text);
  if (custom) {
    const code = custom[0].includes("0x") ? parseInt(custom[1], 16) : Number(custom[1]);
    return ERROR_NAMES.get(code) ?? `custom ${code}`;
  }
  return String(e?.message ?? e).split("\n")[0];
}

export async function waitPastSlot(slot: number) {
  while ((await connection.getSlot("confirmed")) <= slot) await sleep(300);
}
