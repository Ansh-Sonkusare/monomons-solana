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
export const explorerAddress = (k: { toBase58(): string }) => `https://explorer.solana.com/address/${k.toBase58()}?cluster=${CLUSTER}`;
export const explorer = (sig: string) => `https://explorer.solana.com/tx/${sig}?cluster=${CLUSTER}`;

export const ata = (owner: PublicKey, mint: PublicKey) => getAssociatedTokenAddressSync(mint, owner, true);
export const TOKEN = { tokenProgram: TOKEN_PROGRAM_ID, associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID, systemProgram: SystemProgram.programId };
export const bn = (n: number) => new BN(Math.round(n));

// ---------- wallets ----------
/** What every signing path needs. A Wallet Standard wallet, the browser burner and the seeded demo players all look like this. */
export type Wallet = {
  kind: "adapter" | "burner" | "demo";
  name: string;
  icon?: string;
  publicKey: PublicKey;
  /** Solana chains the wallet lists (Wallet Standard), when it says. */
  chains?: readonly string[];
  signTransaction: (tx: Transaction) => Promise<Transaction>;
  /** One approval for many transactions. Wallets without it sign one at a time. */
  signAllTransactions: (txs: Transaction[]) => Promise<Transaction[]>;
};

const keypairWallet = (kind: "burner" | "demo", name: string, kp: Keypair): Wallet => ({
  kind, name, publicKey: kp.publicKey,
  signTransaction: async (tx) => { tx.partialSign(kp); return tx; },
  signAllTransactions: async (txs) => { txs.forEach((tx) => tx.partialSign(kp)); return txs; },
});

/** A browser-local devnet keypair, so the game runs without an extension. */
export function burnerWallet(): Wallet {
  const KEY = "monomons-burner";
  let saved = localStorage.getItem(KEY);
  if (!saved) {
    saved = JSON.stringify(Array.from(Keypair.generate().secretKey));
    localStorage.setItem(KEY, saved);
  }
  return keypairWallet("burner", "Burner", Keypair.fromSecretKey(Uint8Array.from(JSON.parse(saved))));
}

/** Localnet only: the seeded demo players, whose keys scripts/localnet/seed-v4.mjs writes to app/public/demo-player.json. */
export async function demoPlayerKeypair(who: "demo" | "rival"): Promise<Keypair> {
  const keys = await fetch("/demo-player.json").then((r) => { if (!r.ok) throw new Error("No demo players. Run scripts/localnet/seed-v4.mjs first."); return r.json(); });
  return Keypair.fromSecretKey(Uint8Array.from(keys[who]));
}
export const demoWallet = async (who: "demo" | "rival"): Promise<Wallet> => keypairWallet("demo", who === "demo" ? "Demo player" : "Rival", await demoPlayerKeypair(who));

// ---------- sending ----------
const ERRORS = new Map<number, string>(((idl as any).errors as { code: number; name: string; msg?: string }[]).map((e) => [e.code, e.msg ?? e.name]));

/** Wallet-side failures a player can act on. Adapter errors wrap the wallet's own error in `.error`. */
function walletProblem(e: unknown): string | null {
  const inner = (e as { error?: { message?: string; code?: number } })?.error;
  const text = `${(e as Error)?.message ?? ""} ${inner?.message ?? ""}`;
  if (inner?.code === 4001 || (e as { code?: number })?.code === 4001 || /user rejected|rejected the request|request (was )?(rejected|declined|cancel)|user (declined|denied|cancel)/i.test(text)) return "You cancelled the request in your wallet. Nothing was sent.";
  if (/wallet (is )?locked|locked wallet|unlock/i.test(text)) return "Your wallet is locked. Unlock it, then try again.";
  if (/not (been )?connected|WalletNotConnected/i.test(text) || (e as Error)?.name === "WalletNotConnectedError") return "No wallet is connected. Connect one first.";
  return null;
}

/** Turns a failed send into one readable line: the program's error name when it has one. */
export function describeError(e: unknown): string {
  const wallet = walletProblem(e);
  if (wallet) return wallet;
  const logs: string[] = (e as SendTransactionError)?.logs ?? (e as any)?.transactionLogs ?? [];
  const anchor = logs.map((l) => /Error Code: (\w+)\. Error Number: \d+\. Error Message: (.*)\./.exec(l)).find(Boolean);
  if (anchor?.[1] === "InstructionFallbackNotFound") return "The live program doesn't support this yet. It arrives with the next program upgrade.";
  if (anchor) return `${anchor[1]}: ${anchor[2]}`;
  const custom = /custom program error: 0x([0-9a-f]+)/.exec(String((e as Error)?.message ?? e));
  if (custom && parseInt(custom[1], 16) === 101) return "The live program doesn't support this yet. It arrives with the next program upgrade.";
  if (custom) return ERRORS.get(parseInt(custom[1], 16)) ?? `program error ${parseInt(custom[1], 16)}`;
  const msg = String((e as Error)?.message ?? e);
  if (/insufficient lamports|insufficient funds for (fee|rent)|Attempt to debit an account but found no record/.test(msg)) return "Not enough SOL for fees or rent. Get devnet SOL at faucet.solana.com (burners can use Airdrop in Wallet).";
  return msg.split("\n")[0].slice(0, 200);
}

type Step = { ixs: TransactionInstruction[]; extraSigners?: Keypair[]; units?: number };
type Built = { tx: Transaction; blockhash: string; lastValidBlockHeight: number };

async function build(w: Wallet, { ixs, extraSigners = [], units = 400_000 }: Step): Promise<Built> {
  const tx = new Transaction().add(ComputeBudgetProgram.setComputeUnitLimit({ units }), ...ixs);
  const { blockhash, lastValidBlockHeight } = await connection.getLatestBlockhash();
  tx.feePayer = w.publicKey;
  tx.recentBlockhash = blockhash;
  if (extraSigners.length) tx.partialSign(...extraSigners);
  return { tx, blockhash, lastValidBlockHeight };
}

async function land(signed: Transaction, { blockhash, lastValidBlockHeight }: Built): Promise<string> {
  const sig = await connection.sendRawTransaction(signed.serialize());
  const res = await connection.confirmTransaction({ signature: sig, blockhash, lastValidBlockHeight }, "confirmed");
  if (res.value.err) throw new Error(`Transaction failed: ${JSON.stringify(res.value.err)}`);
  return sig;
}

/** Signs with the wallet (the adapter's signTransaction for a real wallet), sends, and waits for confirmation. */
export async function send(w: Wallet, ixs: TransactionInstruction[], extraSigners: Keypair[] = [], units = 400_000): Promise<string> {
  const built = await build(w, { ixs, extraSigners, units });
  return land(await w.signTransaction(built.tx), built);
}

/** One wallet approval for several transactions that do not depend on each other's signatures. Returns one sender per step, to call in order. */
export async function signBatch(w: Wallet, steps: Step[]): Promise<(() => Promise<string>)[]> {
  const built = await Promise.all(steps.map((s) => build(w, s)));
  const signed = await w.signAllTransactions(built.map((b) => b.tx));
  return signed.map((tx, i) => () => land(tx, built[i]));
}

export const short = (k: PublicKey | string) => { const s = k.toString(); return `${s.slice(0, 4)}…${s.slice(-4)}`; };
/** Token base units to a UI number. */
export const mono = (n: BN | number) => (typeof n === "number" ? n : Number(n.toString()) / UNIT);
