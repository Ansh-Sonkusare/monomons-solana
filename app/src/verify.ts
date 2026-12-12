// Reads Monomons chain data and explains it: transactions, hero accounts, wallets, and the reveal recompute.
import { EventParser } from "@coral-xyz/anchor";
import BN from "bn.js";
import {
  ComputeBudgetProgram, LAMPORTS_PER_SOL, PublicKey, SystemProgram,
  type ParsedInstruction, type ParsedTransactionWithMeta, type PartiallyDecodedInstruction, type TransactionResponse, type VersionedTransactionResponse,
} from "@solana/web3.js";
import { ASSOCIATED_TOKEN_PROGRAM_ID, TOKEN_PROGRAM_ID } from "@solana/spl-token";
import { UNIT, ata, connection, describeError, short } from "./chain";
import { heroMeta } from "./heroes";
import { HARD_FOUR, PDA, SLOT_HASHES, SOFT_FOUR, program, type Character, type Snapshot } from "./v4";

const idl = program.idl as any;
const coder = program.coder as any;
const PID = program.programId;
const events = new EventParser(PID, program.coder);
const same = (a: string, b: string) => a.replace(/_/g, "").toLowerCase() === b.replace(/_/g, "").toLowerCase();
const k58 = (k: PublicKey) => k.toBase58();

// ---------- labels ----------
export type Labels = Map<string, string>;

const charName = (snap: Snapshot, c: Pick<Character, "heroId" | "serial">) => `${heroMeta(c.heroId).name} ${snap.heroes.get(c.heroId)?.stars ?? "?"}★ #${c.serial}`;

/** Every account the app can name, keyed by base58. */
export function labels(snap: Snapshot, me: PublicKey | null): Labels {
  const m: Labels = new Map();
  const put = (k: PublicKey, v: string) => m.set(k58(k), v);
  put(PID, "Monomons program");
  put(SystemProgram.programId, "System program");
  put(TOKEN_PROGRAM_ID, "Token program");
  put(ASSOCIATED_TOKEN_PROGRAM_ID, "Associated token program");
  put(ComputeBudgetProgram.programId, "Compute budget program");
  put(SLOT_HASHES, "SlotHashes sysvar (the randomness source)");
  put(PDA.config, "Game config");
  put(PDA.monoMint, "MONO mint");
  put(PDA.seasonVault, "Season vault (MONO fees)");
  if (snap.config) { put(snap.config.usdcMint, "USDC mint"); put(snap.config.treasury, "USDC treasury"); }
  for (const [id] of snap.heroes) put(PDA.hero(id), `Hero definition: ${heroMeta(id).name}`);
  for (const { banner } of snap.banners) put(banner.pk, `${bannerName(banner.id)} banner (deck)`);
  for (const c of snap.characters.values()) { put(c.pk, charName(snap, c)); put(PDA.listing(c.pk), `Listing of ${charName(snap, c)}`); }
  for (const c of snap.cosmetics) put(PDA.cosmetic(c.id), `Cosmetic #${c.id}`);
  for (const [w, name] of snap.names) m.set(w, name);
  if (me) {
    put(me, "Your wallet");
    put(PDA.player(me), "Your player record");
    put(ata(me, PDA.monoMint), "Your MONO account");
    if (snap.config) put(ata(me, snap.config.usdcMint), "Your USDC account");
    put(PDA.wardrobe(me), "Your wardrobe");
    for (const { banner } of snap.banners) put(PDA.pity(banner.pk, me), `Your pity on the ${bannerName(banner.id)} banner`);
  }
  return m;
}
export const bannerName = (id: number) => (id === 1 ? "Main" : id === 2 ? "Premium" : `#${id}`);

// ---------- shared ----------
export type Kv = [string, string];
/** One decoded value as text: keys stay base58, numbers stay exact, enums show their variant. */
export function show(v: unknown): string {
  if (v === null || v === undefined) return "none";
  if (v instanceof PublicKey) return k58(v);
  if (BN.isBN(v)) return v.toString();
  if (Array.isArray(v)) return v.length > 12 && typeof v[0] === "number" ? `[${v.length} bytes]` : `[${v.map(show).join(", ")}]`;
  if (typeof v === "object") {
    const keys = Object.keys(v as object);
    if (keys.length === 1 && typeof (v as any)[keys[0]] === "object" && Object.keys((v as any)[keys[0]] ?? {}).length === 0) return keys[0];
    return `{ ${keys.map((k) => `${k}: ${show((v as any)[k])}`).join(", ")} }`;
  }
  return String(v);
}
const kvs = (o: Record<string, unknown>): Kv[] => Object.entries(o).filter(([k]) => k !== "bump").map(([k, v]) => [k, show(v)]);
const num = (v: unknown) => (BN.isBN(v) ? Number((v as BN).toString()) : Number(v));
const mono = (v: unknown) => fmt(num(v) / UNIT);
export const fmt = (n: number, d = 2) => n.toLocaleString("en-US", { maximumFractionDigits: d, minimumFractionDigits: Math.min(d, 2) });
export const sol = (lamports: number) => `${(lamports / LAMPORTS_PER_SOL).toFixed(9).replace(/0+$/, "").replace(/\.$/, "")} SOL`;

/** A program account decoded by its 8-byte discriminator, or null when no IDL account type matches. */
export function decodeAccount(data: Uint8Array): { type: string; value: any } | null {
  const head = Array.from(data.subarray(0, 8)).join();
  const def = (idl.accounts as { name: string; discriminator: number[] }[]).find((a) => a.discriminator.join() === head);
  return def ? { type: def.name, value: coder.accounts.decode(def.name, Buffer.from(data)) } : null;
}

// ---------- transactions ----------
export type Acct = { role: string; pk: PublicKey };
export type Ix = { name: string; say: string; accounts: Acct[]; args: Kv[]; pullFair?: { pull: PublicKey; banner: PublicKey; pity: PublicKey } };
export type Delta = { who: PublicKey; text: string; up: boolean };
export type TxView = {
  sig: string; ok: boolean; error?: string; slot: number; time: number | null; fee: number; feePayer: PublicKey;
  ixs: Ix[]; events: string[]; housekeeping: string | null; sol: Delta[]; tokens: Delta[]; supply: string[]; logs: string[];
};

type Say = (x: { a: any; acc: Record<string, PublicKey>; L: (k: PublicKey) => string; snap: Snapshot }) => string;
const stakeText = (s: unknown) => (num(s) ? `staked at ${mono(s)} MONO a side` : "unstaked (a friendly)");
/** A plain sentence per instruction. Instructions not listed here fall back to their name and decoded arguments. */
const SAY: Record<string, Say> = {
  pull: ({ a, acc, L, snap }) => {
    const b = snap.banners.find((x) => x.banner.pk.equals(acc.banner))?.banner;
    const pay = Object.keys(a.pay)[0] === "stardust" ? "Stardust" : "MONO";
    return `Summoned ${a.count}× on the ${L(acc.banner)}${b ? `, paying ${fmt(b.price * a.count)} ${pay}` : ""}. The cards are fixed by the hash of a slot 8 slots in the future, which nobody knew when this was sent.`;
  },
  reveal: ({ acc, L }) => `Revealed pull ${short(acc.pull)} for ${L(acc.puller)}: read the SlotHashes sysvar, drew from the deck and created the hero accounts.`,
  buyMono: ({ a, snap }) => `Bought ${mono(a.amount)} MONO${snap.config ? ` for ${fmt((num(a.amount) / UNIT) * snap.config.monoPrice)} USDC, paid to the treasury` : ""}. New MONO is minted only here.`,
  register: () => "Registered a player record and lent the three starter heroes.",
  claimMissions: () => "Claimed this month's missions for Stardust.",
  list: ({ a, acc, L }) => `Listed ${L(acc.character)} on the market for ${mono(a.price)} MONO.`,
  cancel: ({ acc, L }) => `Took ${L(acc.character)} off the market.`,
  buy: ({ a, acc, L, snap }) => `Bought ${L(acc.character)} from ${L(acc.seller)} for ${mono(a.expectedPrice)} MONO${snap.config ? `; ${snap.config.resaleFeeBps / 100}% of it went to the season vault` : ""}. Its owner field now names the buyer.`,
  fuse: ({ acc, L }) => `Fused ${L(acc.dup)} (a duplicate of ${L(acc.keep)}) into shards. The duplicate's account is closed.`,
  ascend: ({ acc, L }) => `Burned ${L(acc.dup)} to raise ${L(acc.main)} one constellation level.`,
  buyCosmetic: ({ a, acc, L }) => `Bought ${L(acc.cosmetic)} with ${a.withShards ? "shards" : "MONO (burned)"}.`,
  claimUsername: ({ a }) => `Claimed the username “${a.name}”.`,
  releaseUsername: () => "Released this wallet's username.",
  forfeitPull: ({ acc }) => `Forfeited pull ${short(acc.pull)}: its slot hash aged out before anyone revealed it.`,
  rerollPull: ({ acc }) => `Gave pull ${short(acc.pull)} a new target slot because its slot was skipped.`,
  createMatch: ({ a, L }) => `Opened a 3v3 match ${stakeText(a.stake)} against ${(a.opponent as PublicKey).equals(PublicKey.default) ? "anyone" : L(a.opponent)}.`,
  joinMatch: ({ acc, L }) => `Joined match ${L(acc.arenaMatch)}.`,
  cancelMatch: ({ acc, L }) => `Cancelled match ${L(acc.arenaMatch)} before anyone joined.`,
  closeMatch: ({ acc, L }) => `Closed finished match ${L(acc.arenaMatch)} and paid out its escrow.`,
  commit: () => "Locked in a hidden choice as a sha256 commitment. It is revealed next and must match.",
  revealPick: ({ a }) => `Revealed the team pick: ${show(a.pick)}.`,
  revealTurn: ({ a }) => `Revealed this turn's action: ${show(a.action)}.`,
  chooseReplacement: ({ a }) => `Sent in the reserve from bring slot ${a.slotIndex}.`,
  claimMatchTimeout: () => "Claimed the match: the other player missed their window.",
  rateMatch: () => "Rated the finished ranked match (integer Elo, zero-sum).",
  createProfile: () => "Created a ranked profile for the season.",
  joinQueue: ({ a }) => `Joined ranked queue bucket ${a.bucketId}.`,
  leaveQueue: () => "Left the ranked queue.",
  pairQueue: () => "Paired two queued ranked players into a match.",
  createChallenge: ({ a }) => `Opened a duel challenge for ${mono(a.wager)} MONO.`,
  acceptChallenge: () => "Accepted a duel challenge.",
  takeTurn: ({ a }) => `Played a duel turn: ${show(a.mv)}.`,
  startPve: ({ acc, L }) => `Started a PvE duel with ${L(acc.character)}.`,
  commitPveTurn: ({ a }) => `Committed a PvE move: ${show(a.mv)}.`,
  resolvePveTurn: () => "Resolved a PvE turn from a slot hash.",
  claimTimeout: () => "Claimed a duel the other side let time out.",
};

function eventSentence(e: { name: string; data: any }, snap: Snapshot, L: (k: PublicKey) => string, bannerPk?: PublicKey): string {
  const d = e.data;
  if (same(e.name, "PullRevealed")) {
    const b = bannerPk && snap.banners.find((x) => x.banner.pk.equals(bannerPk))?.banner;
    const got = (d.heroes as number[]).map((id, i) => `${heroMeta(id).name} ${snap.heroes.get(id)?.stars ?? "?"}★, copy #${d.serials[i]}`).join("; ");
    const parts = [`Revealed ${d.heroes.length} hero${d.heroes.length === 1 ? "" : "es"}: ${got}.`];
    parts.push(`5★ pity now ${d.sinceFive}/${b ? b.odds.hard5 : "?"}, ${d.sinceFour === 0 ? "4★ reset" : `4★ pity ${d.sinceFour}/${HARD_FOUR}`}.`);
    if (b?.featured != null) {
      const f = heroMeta(b.featured).name.split(" ")[0];
      parts.push(b.odds.featuredBps >= 10_000 ? `Every 5★ on this banner is ${f}.` : d.guaranteed ? `Next 5★ is guaranteed to be ${f}.` : `Next 5★ is a 50/50 for ${f}.`);
    }
    return parts.join(" ");
  }
  if (same(e.name, "BattleFinished")) {
    const pve = Object.keys(d.mode)[0] === "pve";
    return `Duel finished after ${d.turns} turns. ${d.winner === 0 ? "The challenger" : "The other side"} won${num(d.payout) ? `, paid ${mono(d.payout)} ${pve ? "Stardust" : "MONO"}` : ""}.`;
  }
  if (same(e.name, "MatchRated")) {
    const side = (i: number) => `${L(d.players[i])} ${d.before[i]} → ${d.after[i]} (${d.delta[i] >= 0 ? "+" : ""}${d.delta[i]})`;
    return `Ranked result${d.winner == null ? " (draw)" : ""}: ${side(0)}; ${side(1)}.${d.repeat ? " A repeat opponent, so no rating moved." : ""}`;
  }
  if (same(e.name, "MatchSettled")) return `Match settled after ${d.turns} turns: ${d.winner == null ? "a draw" : `player ${d.winner + 1} won`}. Transcript hash ${Buffer.from(d.transcript).toString("hex").slice(0, 16)}….`;
  return `${e.name}: ${kvs(d).map(([k, v]) => `${k} ${v}`).join(", ")}`;
}

const isParsed = (ix: ParsedInstruction | PartiallyDecodedInstruction): ix is ParsedInstruction => "parsed" in ix;

export async function readTx(sig: string, snap: Snapshot, names: Labels): Promise<TxView> {
  const tx: ParsedTransactionWithMeta | null = await connection.getParsedTransaction(sig, { maxSupportedTransactionVersion: 0, commitment: "confirmed" });
  if (!tx) throw new Error("No transaction with this signature on this RPC. It may be on another cluster or too old for this node.");
  const meta = tx.meta!;
  const keys = tx.transaction.message.accountKeys.map((k) => k.pubkey);
  const tokenOwners = new Map<string, { owner?: string; mint: string }>();
  for (const t of [...(meta.preTokenBalances ?? []), ...(meta.postTokenBalances ?? [])]) tokenOwners.set(k58(keys[t.accountIndex]), { owner: t.owner, mint: t.mint });
  const sym = (mint: string) => (mint === k58(PDA.monoMint) ? "MONO" : snap.config && mint === k58(snap.config.usdcMint) ? "USDC" : `tokens of ${short(mint)}`);
  const L = (k: PublicKey) => {
    const s = k58(k);
    const t = tokenOwners.get(s);
    return names.get(s) ?? (t?.owner ? `${sym(t.mint)} account of ${names.get(t.owner) ?? short(t.owner)}` : short(s));
  };

  // Accounts this transaction closed (a fused or ascended duplicate, a sold listing) are gone from the snapshot.
  keys.forEach((k, i) => { if (meta.preBalances[i] > 0 && meta.postBalances[i] === 0 && !names.has(k58(k))) names.set(k58(k), `${short(k)} (closed in this transaction)`); });
  const parsedEvents = [...events.parseLogs(meta.logMessages ?? [])];
  const ixs: Ix[] = [];
  let bannerOfReveal: PublicKey | undefined;
  const noise = new Map<string, number>();
  for (const ix of tx.transaction.message.instructions) {
    if (!ix.programId.equals(PID) || isParsed(ix)) {
      const what = isParsed(ix) ? `${ix.program} ${ix.parsed?.type ?? ""}`.trim() : L(ix.programId);
      noise.set(what, (noise.get(what) ?? 0) + 1);
      continue;
    }
    const dec = coder.instruction.decode(ix.data, "base58") as { name: string; data: any } | null;
    const def = dec && (idl.instructions as any[]).find((d) => same(d.name, dec.name));
    if (!dec || !def) { ixs.push({ name: "unknown Monomons instruction", say: "This program's IDL does not know this instruction.", accounts: ix.accounts.map((pk, i) => ({ role: `#${i}`, pk })), args: [] }); continue; }
    const roles: string[] = def.accounts.map((a: any) => a.name);
    const accounts = ix.accounts.map((pk, i) => ({ role: roles[i] ?? (same(def.name, "reveal") ? `new hero account ${i - roles.length + 1}` : `extra ${i - roles.length + 1}`), pk }));
    const acc = Object.fromEntries(accounts.map((x) => [x.role, x.pk]));
    const say = SAY[def.name] ?? SAY[def.name.replace(/_(\w)/g, (_: string, c: string) => c.toUpperCase())];
    const view: Ix = { name: def.name, say: say ? say({ a: dec.data, acc, L, snap }) : "", accounts, args: kvs(dec.data) };
    if (same(def.name, "reveal")) { bannerOfReveal = acc.banner; view.pullFair = { pull: acc.pull, banner: acc.banner, pity: acc.pity }; }
    ixs.push(view);
  }

  // New hero accounts from a reveal get their names from the event.
  for (const e of parsedEvents) if (same(e.name, "PullRevealed")) {
    const pull = (e.data as any).pull as PublicKey;
    (e.data as any).heroes.forEach((id: number, i: number) => names.set(k58(PDA.character(pull, i)), `New hero: ${heroMeta(id).name} #${(e.data as any).serials[i]}`));
  }

  const born = keys.map((_, i) => meta.preBalances[i] === 0 && meta.postBalances[i] > 0);
  const rent = keys.reduce((s, _, i) => (born[i] ? s + meta.postBalances[i] : s), 0);
  const nBorn = born.filter(Boolean).length;
  for (const inner of meta.innerInstructions ?? []) for (const ix of inner.instructions) {
    if (isParsed(ix) && ix.program !== "spl-token") noise.set(`${ix.program} ${ix.parsed?.type ?? ""}`.trim(), (noise.get(`${ix.program} ${ix.parsed?.type ?? ""}`.trim()) ?? 0) + 1);
  }
  const parts: string[] = [];
  if (nBorn) parts.push(`created ${nBorn} account${nBorn === 1 ? "" : "s"}, paid ${sol(rent)} rent`);
  const units = [...tx.transaction.message.instructions].find((ix) => isParsed(ix) && ix.program === "compute-budget" && ix.parsed?.type === "setComputeUnitLimit") as ParsedInstruction | undefined;
  if (units) parts.push(`set a compute limit of ${fmt(units.parsed.info.units, 0)} units`);
  const other = [...noise.entries()].filter(([k]) => !/^(system|compute-budget|Compute budget)/.test(k));
  if (other.length) parts.push(other.map(([k, n]) => `${k}${n > 1 ? ` ×${n}` : ""}`).join(", "));
  const housekeeping = parts.length ? `${parts.join("; ")}.` : null;

  const solDeltas: Delta[] = keys.flatMap((k, i) => {
    const d = meta.postBalances[i] - meta.preBalances[i] + (i === 0 ? meta.fee : 0);
    if (!d || born[i]) return [];
    return [{ who: k, up: d > 0, text: `${d > 0 ? "+" : "−"}${sol(Math.abs(d))}${i === 0 ? " (besides the fee)" : ""}` }];
  });
  const amt = (b: { uiTokenAmount: { amount: string; decimals: number } } | undefined) => (b ? Number(b.uiTokenAmount.amount) / 10 ** b.uiTokenAmount.decimals : 0);
  const idxs = new Set([...(meta.preTokenBalances ?? []), ...(meta.postTokenBalances ?? [])].map((t) => t.accountIndex));
  const tokens: Delta[] = [...idxs].flatMap((i) => {
    const pre = meta.preTokenBalances?.find((t) => t.accountIndex === i), post = meta.postTokenBalances?.find((t) => t.accountIndex === i);
    const d = amt(post) - amt(pre);
    if (Math.abs(d) < 1e-9) return [];
    const t = (post ?? pre)!;
    return [{ who: names.has(k58(keys[i])) || !t.owner ? keys[i] : new PublicKey(t.owner), up: d > 0, text: `${d > 0 ? "+" : "−"}${fmt(Math.abs(d))} ${sym(t.mint)}` }];
  });
  const supply: string[] = [];
  for (const inner of meta.innerInstructions ?? []) for (const ix of inner.instructions) {
    if (!isParsed(ix) || ix.program !== "spl-token") continue;
    const { type, info } = ix.parsed ?? {};
    const sym2 = info?.mint ? sym(info.mint) : "MONO";
    const n = info?.amount ?? info?.tokenAmount?.amount;
    if (/^burn/.test(type)) supply.push(`Burned ${fmt(Number(n) / UNIT)} ${sym2}: removed from supply for good.`);
    if (/^mintTo/.test(type)) supply.push(`Minted ${fmt(Number(n) / UNIT)} ${sym2}.`);
  }

  return {
    sig, ok: !meta.err, error: meta.err ? describeError({ logs: meta.logMessages ?? [], message: JSON.stringify(meta.err) }) : undefined,
    slot: tx.slot, time: tx.blockTime ?? null, fee: meta.fee, feePayer: keys[0],
    ixs, events: parsedEvents.map((e) => eventSentence(e, snap, L, bannerOfReveal)), housekeeping, sol: solDeltas, tokens, supply, logs: meta.logMessages ?? [],
  };
}

// ---------- the reveal recompute ----------
type HSlot = { heroId: number; rarity: number; supply: number; minted: number };
export type Track = { sinceFive: number; sinceFour: number; guaranteed: boolean };
type OddsT = { base5Bps: number; soft5: number; step5Bps: number; hard5: number; base4Bps: number; featuredBps: number };
export type Drawn = { heroId: number; serial: number; roll: number; p5: number; p4: number; wanted: number; got: number; coin: number; pickAt: bigint; pickOf: bigint };

const rate = (n: number, base: number, soft: number, step: number, hard: number) => (n >= hard ? 10_000 : n >= soft ? Math.min(10_000, base + step * (n - soft + 1)) : base);
const word = (b: Uint8Array, at: number) => new DataView(b.buffer, b.byteOffset + at, 8).getBigUint64(0, true);
const sha256 = async (...parts: Uint8Array[]) => {
  const all = new Uint8Array(parts.reduce((s, p) => s + p.length, 0));
  parts.reduce((at, p) => { all.set(p, at); return at + p.length; }, 0);
  return new Uint8Array(await crypto.subtle.digest("SHA-256", all));
};

/** A line-for-line port of `gacha::draw`: one draw, mutating stock and pity. */
function draw(slots: HSlot[], featured: number | null, odds: OddsT, pity: Track, seed: Uint8Array): Drawn | null {
  const roll = Number(word(seed, 0) % 10_000n);
  const rPick = word(seed, 8);
  const coin = Number(word(seed, 16) % 10_000n);
  const n5 = Math.min(255, pity.sinceFive + 1), n4 = Math.min(255, pity.sinceFour + 1);
  const p5 = rate(n5, odds.base5Bps, odds.soft5, odds.step5Bps, odds.hard5);
  const p4 = rate(n4, odds.base4Bps, SOFT_FOUR, 5_100, HARD_FOUR);
  const wanted = roll < p5 ? 2 : roll < p5 + p4 ? 1 : 0;
  const left = (s: HSlot) => Math.max(0, s.supply - s.minted);
  const order = [wanted, ...[1, 0].filter((r) => r < wanted), ...[1, 2].filter((r) => r > wanted)];
  const rarity = order.find((r) => slots.some((s) => s.rarity === r && left(s) > 0));
  if (rarity === undefined) return null;
  let pickAt = 0n, pickOf = 0n;
  const pick = (pred: (s: HSlot) => boolean): number | null => {
    const total = slots.filter(pred).reduce((t, s) => t + BigInt(left(s)), 0n);
    if (total === 0n) return null;
    let at = rPick % total;
    pickAt = at; pickOf = total;
    for (let i = 0; i < slots.length; i++) {
      if (!pred(slots[i])) continue;
      const l = BigInt(left(slots[i]));
      if (at < l) return i;
      at -= l;
    }
    return null;
  };
  let slot: number | null;
  if (featured !== null && rarity === 2) {
    const feat = (s: HSlot) => s.rarity === 2 && s.heroId === featured && left(s) > 0;
    const other = (s: HSlot) => s.rarity === 2 && s.heroId !== featured && left(s) > 0;
    slot = pity.guaranteed || coin < odds.featuredBps ? pick(feat) ?? pick(other) : pick(other) ?? pick(feat);
  } else slot = pick((s) => s.rarity === rarity && left(s) > 0);
  if (slot === null) return null;
  const s = slots[slot];
  s.minted += 1;
  if (s.rarity === 2) Object.assign(pity, { sinceFive: 0, sinceFour: 0, guaranteed: featured !== null && s.heroId !== featured });
  else if (s.rarity === 1) Object.assign(pity, { sinceFive: Math.min(n5, odds.hard5), sinceFour: 0 });
  else Object.assign(pity, { sinceFive: Math.min(n5, odds.hard5), sinceFour: Math.min(n4, HARD_FOUR) });
  return { heroId: s.heroId, serial: s.minted, roll, p5, p4, wanted, got: s.rarity, coin, pickAt, pickOf };
}

/** `gacha::draw_many`: one draw uses the value itself, a 10-pull uses sha256(value || i) per draw. */
async function drawMany(slots: HSlot[], featured: number | null, odds: OddsT, pity: Track, value: Uint8Array, count: number): Promise<Drawn[]> {
  const out: Drawn[] = [];
  for (let i = 0; i < count; i++) {
    const d = draw(slots, featured, odds, pity, count === 1 ? value : await sha256(value, Uint8Array.of(i)));
    if (!d) break;
    out.push(d);
  }
  return out;
}

const hex = (b: Uint8Array) => Buffer.from(b).toString("hex");

/** The SlotHashes sysvar as it is now: (slot, hash) newest first. */
async function slotHashes(): Promise<{ slot: number; hash: Uint8Array }[]> {
  const info = await connection.getAccountInfo(SLOT_HASHES);
  if (!info) throw new Error("This RPC returned no SlotHashes sysvar.");
  const d = info.data;
  const n = Number(d.readBigUInt64LE(0));
  return Array.from({ length: n }, (_, i) => ({ slot: Number(d.readBigUInt64LE(8 + i * 40)), hash: new Uint8Array(d.subarray(16 + i * 40, 48 + i * 40)) }));
}

type Revealed = { pull: string; heroes: number[]; serials: number[]; track: Track; pity?: string };
/** PullRevealed events in these transactions, each with the pity account of the reveal that emitted it. */
async function revealsIn(sigs: string[]): Promise<Map<string, Revealed[]>> {
  const out = new Map<string, Revealed[]>();
  for (let i = 0; i < sigs.length; i += 50) {
    const txs = await connection.getTransactions(sigs.slice(i, i + 50), { maxSupportedTransactionVersion: 0, commitment: "confirmed" });
    txs.forEach((tx, j) => out.set(sigs[i + j], tx ? revealsOf(tx) : []));
  }
  return out;
}
function revealsOf(tx: TransactionResponse | VersionedTransactionResponse): Revealed[] {
  const msg = tx.transaction.message as any;
  const keys: PublicKey[] = msg.staticAccountKeys ?? msg.accountKeys;
  const ixs: { programIdIndex: number; accounts?: number[]; accountKeyIndexes?: number[]; data: string | Uint8Array }[] = msg.compiledInstructions ?? msg.instructions;
  const pityOf = new Map<string, string>();
  for (const ix of ixs) {
    if (!keys[ix.programIdIndex]?.equals(PID)) continue;
    const data = typeof ix.data === "string" ? ix.data : Buffer.from(ix.data);
    const dec = coder.instruction.decode(data, typeof ix.data === "string" ? "base58" : undefined);
    if (!dec || !same(dec.name, "reveal")) continue;
    const a = (ix.accounts ?? ix.accountKeyIndexes)!.map((x) => keys[x]);
    pityOf.set(k58(a[4]), k58(a[3]));
  }
  return [...events.parseLogs(tx.meta?.logMessages ?? [])].filter((e) => same(e.name, "PullRevealed")).map(({ data: d }: any) => ({
    pull: k58(d.pull), heroes: d.heroes, serials: d.serials, track: { sinceFive: d.sinceFive, sinceFour: d.sinceFour, guaranteed: d.guaranteed }, pity: pityOf.get(k58(d.pull)),
  }));
}

async function sigsBetween(k: PublicKey, opts: { until?: string; before?: string }, cap: number, maxSlot = Infinity): Promise<{ sigs: string[]; complete: boolean }> {
  const sigs: string[] = [];
  let before = opts.before;
  for (;;) {
    const page = await connection.getSignaturesForAddress(k, { until: opts.until, before, limit: 1000 }, "confirmed");
    sigs.push(...page.filter((s) => !s.err && s.slot <= maxSlot).map((s) => s.signature));
    if (page.length < 1000) return { sigs, complete: true };
    if (sigs.length >= cap) return { sigs, complete: false };
    before = page[page.length - 1].signature;
  }
}

/** The pity track just before the reveal `sig`: what the previous reveal on this pity account left, or zero if the account was created after it. */
async function pityBeforeOf(sig: string, pity: PublicKey): Promise<{ track: Track; source: string } | { reason: string }> {
  const prev = await sigsBetween(pity, { before: sig }, 2_000);
  for (let i = 0; i < prev.sigs.length; i += 50) {
    const chunk = prev.sigs.slice(i, i + 50);
    const found = await revealsIn(chunk);
    for (const s of chunk) { const r = found.get(s)?.find((e) => e.pity === k58(pity)); if (r) return { track: r.track, source: "the previous reveal on this pity account" }; }
  }
  if (!prev.complete || !prev.sigs.length) return { reason: "Too much pity history to find the previous reveal." };
  // No earlier reveal: the pity is zero only if the oldest transaction on the account is the one that created it.
  const first = await connection.getTransaction(prev.sigs[prev.sigs.length - 1], { maxSupportedTransactionVersion: 0, commitment: "confirmed" });
  const keys = first ? first.transaction.message.getAccountKeys().staticAccountKeys : [];
  const at = keys.findIndex((k) => k.equals(pity));
  if (at < 0 || first!.meta!.preBalances[at] !== 0) return { reason: "This pity account did not start at zero through a pull on this chain (it was preloaded), so the pity before this reveal can't be proven." };
  return { track: { sinceFive: 0, sinceFour: 0, guaranteed: false }, source: "zero: this was the first reveal since the pity account was created" };
}

export type Fair = {
  pull: PublicKey; target: number | null; count: number;
  actual: { heroId: number; serial: number }[];
  /** "match": recomputed and identical. "differs": recomputed and not identical. "aged": the hash left this RPC's sysvar. "unknown": an input could not be read. */
  status: "match" | "differs" | "aged" | "unknown";
  heroesOk?: boolean; pityOk?: boolean; pityRecomputed?: Track; pitySource?: string;
  reason?: string; slotHash?: string; value?: string; pityBefore?: Track; pityAfter?: Track; draws?: Drawn[]; window?: [number, number];
  deck?: { heroId: number; rarity: number; left: number }[];
};

/**
 * Recomputes a reveal the way the program did: value = sha256(hash of the pull's target slot || pull key),
 * then `gacha::draw_many` over the deck and pity as they stood just before this reveal.
 * The deck is rewound from the banner's current counts by every later reveal on the banner; the pity
 * comes from the previous reveal on the same pity account (zero if there was none).
 */
export async function fairCheck(sig: string, x: { pull: PublicKey; banner: PublicKey; pity: PublicKey }): Promise<Fair> {
  const tx = await connection.getTransaction(sig, { maxSupportedTransactionVersion: 0, commitment: "confirmed" });
  const mine = tx ? revealsOf(tx).find((r) => r.pull === k58(x.pull)) : undefined;
  const pullAcc = await (program.account as any).pull.fetchNullable(x.pull);
  const base: Fair = { pull: x.pull, target: pullAcc ? num(pullAcc.targetSlot) : null, count: pullAcc?.count ?? mine?.heroes.length ?? 0, actual: (mine?.heroes ?? []).map((h, i) => ({ heroId: h, serial: mine!.serials[i] })), status: "unknown" };
  if (!mine) return { ...base, reason: "This transaction has no PullRevealed event for the pull, so it did not reveal it." };
  base.pityAfter = mine.track;
  if (base.target === null) return { ...base, reason: "The pull account is gone, so its target slot cannot be read." };

  const pb = await pityBeforeOf(sig, x.pity);
  const entries = await slotHashes();
  const window: [number, number] = [entries[entries.length - 1]?.slot ?? 0, entries[0]?.slot ?? 0];
  const hit = entries.find((e) => e.slot === base.target);
  const known = "track" in pb ? { pityBefore: pb.track, pitySource: pb.source } : {};
  if (!hit) return { ...base, ...known, status: base.target < window[0] ? "aged" : "unknown", window, reason: base.target < window[0] ? undefined : "The target slot is inside the sysvar window but has no entry (skipped)." };
  const value = await sha256(hit.hash, x.pull.toBytes());
  if (!("track" in pb)) return { ...base, window, slotHash: hex(hit.hash), value: hex(value), reason: pb.reason };
  const { track: pityBefore, source: pitySource } = pb;

  // Deck before: the banner now, minus every copy revealed at or after this transaction.
  // The banner is read first, and later reveals are counted only up to the slot it was read at.
  const { context, value: bannerInfo } = await connection.getAccountInfoAndContext(x.banner);
  const bannerAcc = decodeAccount(bannerInfo!.data)!.value;
  const later = await sigsBetween(x.banner, { until: sig }, 3_000, context.slot);
  if (!later.complete) return { ...base, window, slotHash: hex(hit.hash), value: hex(value), pityBefore, reason: "Too many later reveals on this banner to rewind the deck." };
  const slots: HSlot[] = bannerAcc.slots.slice(0, bannerAcc.slotCount).map((s: any) => ({ heroId: s.heroId, rarity: s.rarity, supply: s.supply, minted: s.minted }));
  const undo = (heroes: number[]) => heroes.forEach((h) => { const s = slots.find((z) => z.heroId === h); if (s) s.minted -= 1; });
  for (const rs of (await revealsIn(later.sigs)).values()) for (const r of rs) undo(r.heroes);
  undo(mine.heroes);
  const deck = slots.map((s) => ({ heroId: s.heroId, rarity: s.rarity, left: s.supply - s.minted }));

  const pity = { ...pityBefore };
  const draws = await drawMany(slots, bannerAcc.featured ?? null, bannerAcc.odds, pity, value, base.count);
  const heroesOk = draws.length === base.actual.length && draws.every((d, i) => d.heroId === base.actual[i].heroId && d.serial === base.actual[i].serial);
  const pityOk = pity.sinceFive === mine.track.sinceFive && pity.sinceFour === mine.track.sinceFour && pity.guaranteed === mine.track.guaranteed;
  return { ...base, status: heroesOk && pityOk ? "match" : "differs", heroesOk, pityOk, pityRecomputed: pity, pitySource, window, slotHash: hex(hit.hash), value: hex(value), pityBefore, draws, deck };
}

// ---------- addresses ----------
export type Recent = { sig: string; time: number | null; ok: boolean; what: string };
export type AddrView =
  | { kind: "program"; pk: PublicKey; type: string; value: any; fields: Kv[]; discOk: boolean; recent: Recent[] }
  | { kind: "foreign"; pk: PublicKey; owner: PublicKey; recent: Recent[] }
  | { kind: "wallet"; pk: PublicKey; registered: boolean; name: string | null; lamports: number; mono: number; heroes: Character[]; recent: Recent[] };

async function recent(pk: PublicKey): Promise<Recent[]> {
  const sigs = await connection.getSignaturesForAddress(pk, { limit: 10 }, "confirmed");
  const txs = sigs.length ? await connection.getTransactions(sigs.map((s) => s.signature), { maxSupportedTransactionVersion: 0, commitment: "confirmed" }) : [];
  return sigs.map((s, i) => {
    const tx = txs[i];
    const msg = tx?.transaction.message as any;
    const keys: PublicKey[] = msg?.staticAccountKeys ?? msg?.accountKeys ?? [];
    const names = ((msg?.compiledInstructions ?? msg?.instructions ?? []) as any[]).flatMap((ix) => {
      if (!keys[ix.programIdIndex]?.equals(PID)) return [];
      const dec = coder.instruction.decode(typeof ix.data === "string" ? ix.data : Buffer.from(ix.data), typeof ix.data === "string" ? "base58" : undefined);
      return dec ? [dec.name] : [];
    });
    return { sig: s.signature, time: s.blockTime ?? null, ok: !s.err, what: names.join(", ") || "other" };
  });
}

export async function readAddress(pk: PublicKey, snap: Snapshot): Promise<AddrView> {
  const [info, rec] = await Promise.all([connection.getAccountInfo(pk), recent(pk)]);
  if (info?.owner.equals(PID)) {
    const dec = decodeAccount(info.data);
    return { kind: "program", pk, type: dec?.type ?? "unknown", value: dec?.value, fields: dec ? kvs(dec.value) : [], discOk: !!dec, recent: rec };
  }
  if (info && !info.owner.equals(SystemProgram.programId)) return { kind: "foreign", pk, owner: info.owner, recent: rec };
  const [player, mono] = await Promise.all([
    connection.getAccountInfo(PDA.player(pk)),
    connection.getTokenAccountBalance(ata(pk, PDA.monoMint)).then((b) => Number(b.value.amount) / UNIT).catch(() => 0),
  ]);
  const name = snap.names.get(k58(pk)) ?? null;
  return { kind: "wallet", pk, registered: !!player, name, lamports: info?.lamports ?? 0, mono, heroes: [...snap.characters.values()].filter((c) => c.owner.equals(pk)), recent: rec };
}

/** What the input box holds: a transaction signature or an address. */
export function parseInput(s: string): { sig: string } | { pk: PublicKey } | null {
  const t = s.trim();
  if (/^[1-9A-HJ-NP-Za-km-z]{80,90}$/.test(t)) return { sig: t };
  try { return { pk: new PublicKey(t) }; } catch { return null; }
}
