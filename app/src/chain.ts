import { AnchorProvider, EventParser, Program, type Idl } from "@coral-xyz/anchor";
import BN from "bn.js";
import {
  ComputeBudgetProgram, Connection, Keypair, LAMPORTS_PER_SOL, PublicKey, SendTransactionError, SystemProgram,
  Transaction, TransactionInstruction,
} from "@solana/web3.js";
import { ASSOCIATED_TOKEN_PROGRAM_ID, TOKEN_PROGRAM_ID, getAssociatedTokenAddressSync } from "@solana/spl-token";
import idl from "../../idl/monomons.json";

export const RPC: string = import.meta.env.VITE_RPC_URL ?? "https://api.devnet.solana.com";
export const connection = new Connection(RPC, "confirmed");
export const UNIT = 1_000_000;
export const TIERS = ["Common", "Rare", "Epic", "Legendary"] as const;
export const SPRITE_OF = ["common", "rare", "epic", "legendary"] as const;
export const CLUSTER = RPC.includes("devnet") ? "devnet" : `custom&customUrl=${encodeURIComponent(RPC)}`;
export const explorer = (sig: string) => `https://explorer.solana.com/tx/${sig}?cluster=${CLUSTER}`;

const readOnly = { publicKey: PublicKey.default, signTransaction: async <T,>(t: T) => t, signAllTransactions: async <T,>(t: T) => t };
export const program = new Program(idl as Idl, new AnchorProvider(connection, readOnly as never, { commitment: "confirmed" }));
const acc = program.account as Record<string, any>;

const pda = (...seeds: (Buffer | Uint8Array)[]) => PublicKey.findProgramAddressSync(seeds, program.programId)[0];
const u64 = (n: number) => new BN(n).toArrayLike(Buffer, "le", 8);
const s = (x: string) => Buffer.from(x);
export const PDA = {
  config: pda(s("config")),
  monoMint: pda(s("mono_mint")),
  arenaVault: pda(s("arena_vault")),
  banner: (id: number) => pda(s("banner"), u64(id)),
  player: (w: PublicKey) => pda(s("player"), w.toBuffer()),
  pull: (rnd: PublicKey) => pda(s("pull"), rnd.toBuffer()),
  character: (pull: PublicKey) => pda(s("character"), pull.toBuffer()),
  listing: (c: PublicKey) => pda(s("listing"), c.toBuffer()),
  enemy: (id: number) => pda(s("enemy"), u64(id)),
  battle: (c: PublicKey) => pda(s("battle"), c.toBuffer()),
  escrow: (b: PublicKey) => pda(s("battle_escrow"), b.toBuffer()),
};
export const ata = (owner: PublicKey, mint: PublicKey) => getAssociatedTokenAddressSync(mint, owner, true);
export const TOKEN = { tokenProgram: TOKEN_PROGRAM_ID, associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID, systemProgram: SystemProgram.programId };
export const bn = (n: number) => new BN(Math.round(n));

// ---------- on-chain shapes (as Anchor decodes them) ----------
export type Stats = { hp: number; atk: number; def: number; spd: number };
export type Character = { pk: PublicKey; owner: PublicKey; banner: PublicKey; tier: number; listed: boolean; stats: Stats; inBattle: boolean };
export type Listing = { pk: PublicKey; seller: PublicKey; price: BN; character: Character };
export type Enemy = { pk: PublicKey; enemyId: BN; stats: Stats; rewardBps: number; minWager: BN; maxWager: BN; maxTier: number };
export type Mode = "pvp" | "pve";
export type Status = "open" | "active" | "awaitingRandomness" | "finished";
export type Battle = {
  pk: PublicKey; mode: Mode; status: Status; challenger: PublicKey; challengerChar: PublicKey; opponent: PublicKey; opponentChar: PublicKey;
  target: PublicKey | null; enemy: PublicKey; wager: BN; hp: [number, number]; specialUsed: [boolean, boolean]; guarding: [boolean, boolean];
  toMove: number; turn: number; deadlineSlot: BN; pendingRandomness: PublicKey;
};
export type Config = { admin: PublicKey; treasury: PublicKey; usdcMint: PublicKey; monoPrice: BN; starterGrant: BN; resaleFeeBps: number; battleFeeBps: number; turnTimeoutSlots: BN };
export type Banner = { bannerId: BN; price: BN; tiers: { oddsBps: number; supply: number; minted: number }[]; totalSupply: number; pending: number };
export type PendingPull = { pk: PublicKey; randomness: PublicKey };

const variant = (e: object) => Object.keys(e)[0];
const toBattle = ({ publicKey, account: a }: any): Battle => ({ ...a, pk: publicKey, mode: variant(a.mode), status: variant(a.status) });
const toChar = ({ publicKey, account }: any): Character => ({ ...account, pk: publicKey });

export type Snapshot = {
  slot: number; config: Config | null; banner: Banner | null; enemies: Enemy[]; characters: Map<string, Character>;
  mine: Character[]; listings: Listing[]; battles: Battle[]; pendingPulls: PendingPull[];
  registered: boolean; sol: number; mono: number; usdc: number;
};

const tokenUi = async (k: PublicKey) => {
  const info = await connection.getTokenAccountBalance(k).catch(() => null);
  return info ? Number(info.value.amount) / UNIT : 0;
};

/** Everything the screens read, in one pass. The program's accounts are few enough on devnet to fetch whole. */
export async function load(me: PublicKey | null): Promise<Snapshot> {
  const config: Config | null = await acc.config.fetchNullable(PDA.config);
  const [slot, banner, enemiesRaw, charsRaw, listingsRaw, battlesRaw, pullsRaw] = await Promise.all([
    connection.getSlot(),
    acc.banner.fetchNullable(PDA.banner(1)),
    acc.enemy.all(), acc.character.all(), acc.listing.all(), acc.battle.all(),
    me ? acc.pull.all([{ memcmp: { offset: 8, bytes: me.toBase58() } }]) : Promise.resolve([]),
  ]);
  const characters = new Map<string, Character>(charsRaw.map((c: any) => [c.publicKey.toBase58(), toChar(c)]));
  const listings: Listing[] = listingsRaw.flatMap(({ publicKey, account }: any) => {
    const character = [...characters.values()].find((c) => PDA.listing(c.pk).equals(publicKey));
    return character ? [{ pk: publicKey, ...account, character }] : [];
  });
  const enemies = enemiesRaw.map(({ publicKey, account }: any) => ({ ...account, pk: publicKey }))
    .sort((a: Enemy, b: Enemy) => a.enemyId.cmp(b.enemyId));
  const snap: Snapshot = {
    slot, config, banner, enemies, characters, listings,
    mine: me ? [...characters.values()].filter((c) => c.owner.equals(me)).sort((a, b) => b.tier - a.tier) : [],
    battles: battlesRaw.map(toBattle),
    pendingPulls: pullsRaw.filter((p: any) => !p.account.revealed).map((p: any) => ({ pk: p.publicKey, randomness: p.account.randomness })),
    registered: false, sol: 0, mono: 0, usdc: 0,
  };
  if (me) {
    const [player, sol, mono, usdc] = await Promise.all([
      connection.getAccountInfo(PDA.player(me)),
      connection.getBalance(me),
      tokenUi(ata(me, PDA.monoMint)),
      config ? tokenUi(ata(me, config.usdcMint)) : 0,
    ]);
    Object.assign(snap, { registered: player !== null, sol: sol / LAMPORTS_PER_SOL, mono, usdc });
  }
  return snap;
}

// ---------- wallets ----------
export type Wallet = { kind: "phantom" | "burner"; publicKey: PublicKey; signTransaction: (tx: Transaction) => Promise<Transaction> };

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

export async function send(w: Wallet, ixs: TransactionInstruction[], extraSigners: Keypair[] = []): Promise<string> {
  const tx = new Transaction().add(ComputeBudgetProgram.setComputeUnitLimit({ units: 400_000 }), ...ixs);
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

export type Finished = { winner: number; turns: number; payout: number };

/** The BattleFinished event in a confirmed transaction, if it settled a battle. */
export async function finishedIn(sig: string): Promise<Finished | null> {
  const tx = await connection.getTransaction(sig, { commitment: "confirmed", maxSupportedTransactionVersion: 0 });
  for (const ev of new EventParser(program.programId, program.coder).parseLogs(tx?.meta?.logMessages ?? [])) {
    if (ev.name === "battleFinished" || ev.name === "BattleFinished") {
      const d = ev.data as any;
      return { winner: d.winner, turns: d.turns, payout: Number(d.payout) / UNIT };
    }
  }
  return null;
}

export const short = (k: PublicKey | string) => { const s = k.toString(); return `${s.slice(0, 4)}…${s.slice(-4)}`; };
export const mono = (n: BN | number) => (typeof n === "number" ? n : Number(n.toString()) / UNIT);
