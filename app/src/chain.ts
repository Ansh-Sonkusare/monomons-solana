import BN from "bn.js";
import {
  ComputeBudgetProgram, Connection, Keypair, LAMPORTS_PER_SOL, PublicKey, SendTransactionError, SystemProgram,
  Transaction, TransactionInstruction,
} from "@solana/web3.js";
import { ASSOCIATED_TOKEN_PROGRAM_ID, TOKEN_PROGRAM_ID, getAssociatedTokenAddressSync } from "@solana/spl-token";
import idl from "../../idl/monomons-v4.json";

/** `?rpc=<url>` picks the chain and sticks (localStorage) until `?rpc=` is given empty. */
const pickRpc = (): string => {
  const asked = new URLSearchParams(location.search).get("rpc");
  if (asked !== null) asked ? localStorage.setItem("monomons-rpc", asked) : localStorage.removeItem("monomons-rpc");
  return localStorage.getItem("monomons-rpc") ?? import.meta.env.VITE_RPC_URL ?? "https://api.devnet.solana.com";
};
export const RPC: string = pickRpc();
// The public devnet RPC answers bursts with HTTP 429. Retry those with backoff so a page load survives it.
const politeFetch: typeof fetch = async (input, init) => {
  for (let attempt = 0; ; attempt++) {
    const res = await fetch(input, init);
    if (res.status !== 429 || attempt >= 8) return res;
    await new Promise((r) => setTimeout(r, Math.min(400 * 2 ** attempt, 10_000)));
  }
};
export const connection = new Connection(RPC, { commitment: "confirmed", fetch: politeFetch, disableRetryOnRateLimit: true });
export const UNIT = 1_000_000;
export const CLUSTER = RPC.includes("devnet") ? "devnet" : `custom&customUrl=${encodeURIComponent(RPC)}`;
export const explorer = (sig: string) => `https://explorer.solana.com/tx/${sig}?cluster=${CLUSTER}`;

export const ata = (owner: PublicKey, mint: PublicKey) => getAssociatedTokenAddressSync(mint, owner, true);
export const TOKEN = { tokenProgram: TOKEN_PROGRAM_ID, associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID, systemProgram: SystemProgram.programId };
export const bn = (n: number) => new BN(Math.round(n));

// ---------- wallets ----------
export type Wallet = { kind: "phantom" | "burner" | "demo"; publicKey: PublicKey; signTransaction: (tx: Transaction) => Promise<Transaction> };

export async function connectPhantom(): Promise<Wallet> {
  const p = (window as any).phantom?.solana ?? (window as any).solana;
  if (!p?.isPhantom) throw new Error("Phantom is not installed. Use the burner wallet instead.");
  const { publicKey } = await p.connect();
  return { kind: "phantom", publicKey: new PublicKey(publicKey.toString()), signTransaction: (tx) => p.signTransaction(tx) };
}

/** A browser-local devnet keypair, so the game runs without an extension. */
export function burnerWallet(): Wallet {
  const KEY = "monomons-burner";
  let saved = localStorage.getItem(KEY);
  if (!saved) {
    saved = JSON.stringify(Array.from(Keypair.generate().secretKey));
    localStorage.setItem(KEY, saved);
  }
  const kp = Keypair.fromSecretKey(Uint8Array.from(JSON.parse(saved)));
  return { kind: "burner", publicKey: kp.publicKey, signTransaction: async (tx) => { tx.partialSign(kp); return tx; } };
}

/** Localnet only: the seeded demo players, whose keys scripts/localnet/seed-v4.mjs writes to app/public/demo-player.json. */
export async function demoWallet(who: "demo" | "rival"): Promise<Wallet> {
  const keys = await fetch("/demo-player.json").then((r) => { if (!r.ok) throw new Error("No demo players. Run scripts/localnet/seed-v4.mjs first."); return r.json(); });
  const kp = Keypair.fromSecretKey(Uint8Array.from(keys[who]));
  return { kind: "demo", publicKey: kp.publicKey, signTransaction: async (tx) => { tx.partialSign(kp); return tx; } };
}

// ---------- sending ----------
const ERRORS = new Map<number, string>(((idl as any).errors as { code: number; name: string; msg?: string }[]).map((e) => [e.code, e.msg ?? e.name]));

/** Turns a failed send into one readable line: the program's error name when it has one. */
export function describeError(e: unknown): string {
  const logs: string[] = (e as SendTransactionError)?.logs ?? (e as any)?.transactionLogs ?? [];
  const anchor = logs.map((l) => /Error Code: (\w+)\. Error Number: \d+\. Error Message: (.*)\./.exec(l)).find(Boolean);
  if (anchor) return `${anchor[1]}: ${anchor[2]}`;
  const custom = /custom program error: 0x([0-9a-f]+)/.exec(String((e as Error)?.message ?? e));
  if (custom) return ERRORS.get(parseInt(custom[1], 16)) ?? `program error ${parseInt(custom[1], 16)}`;
  const msg = String((e as Error)?.message ?? e);
  if (/insufficient lamports|Attempt to debit an account but found no record/.test(msg)) return "Not enough SOL for fees. Airdrop some devnet SOL in Wallet.";
  return msg.split("\n")[0].slice(0, 200);
}

export async function send(w: Wallet, ixs: TransactionInstruction[], extraSigners: Keypair[] = [], units = 400_000): Promise<string> {
  const tx = new Transaction().add(ComputeBudgetProgram.setComputeUnitLimit({ units }), ...ixs);
  const { blockhash, lastValidBlockHeight } = await connection.getLatestBlockhash();
  tx.feePayer = w.publicKey;
  tx.recentBlockhash = blockhash;
  if (extraSigners.length) tx.partialSign(...extraSigners);
  const signed = await w.signTransaction(tx);
  const sig = await connection.sendRawTransaction(signed.serialize());
  const res = await connection.confirmTransaction({ signature: sig, blockhash, lastValidBlockHeight }, "confirmed");
  if (res.value.err) throw new Error(`Transaction failed: ${JSON.stringify(res.value.err)}`);
  return sig;
}

export const short = (k: PublicKey | string) => { const s = k.toString(); return `${s.slice(0, 4)}…${s.slice(-4)}`; };
/** Token base units to a UI number. */
export const mono = (n: BN | number) => (typeof n === "number" ? n : Number(n.toString()) / UNIT);
