// 3v3 arena client: direct matches and the ranked queue. Commit-reveal payloads are hashed exactly as programs/monomons-v4/src/commit.rs does.
import { BorshEventCoder } from "@coral-xyz/anchor";
import BN from "bn.js";
import { PublicKey, SystemProgram, TransactionInstruction, type AccountMeta } from "@solana/web3.js";
import { TOKEN, UNIT, ata, bn, connection, send, type Wallet } from "./chain";
import { PDA, program, type Arena, type Brought, type Character, type Profile, type Queue, type QEntry, type Season, type Snapshot, bucketOf } from "./v4";
import idl from "../../idl/monomons-v4.json";

const m = program.methods as Record<string, (...args: any[]) => any>;
const meta = (pubkey: PublicKey, isWritable = false, isSigner = false): AccountMeta => ({ pubkey, isWritable, isSigner });
const chars = (cs: PublicKey[]) => cs.map((c) => meta(c, true));
const heroDefs = (a: Arena) => [...a.bring[0], ...a.bring[1]].map((b) => meta(PDA.hero(b.heroId)));
const disc = (name: string) => Buffer.from((idl as any).instructions.find((i: any) => i.name === name).discriminator);
const raw = (name: string, keys: AccountMeta[], data: Buffer = Buffer.alloc(0)) => new TransactionInstruction({ programId: program.programId, keys, data: Buffer.concat([disc(name), data]) });

// ---------- commit-reveal ----------
export type Pick = { ban: number; picks: [number, number, number]; reserve: number | null };
export type Action = { kind: "use"; move: 0 | 1 | 2 | 3 } | { kind: "switch"; slot: number };
export type Payload = { type: "pick"; pick: Pick } | { type: "turn"; action: Action };

/** Borsh bytes of a Pick or an Action: the program hashes these and takes them as reveal instruction data. */
export function payloadBytes(p: Payload): Buffer {
  if (p.type === "pick") {
    const { ban, picks, reserve } = p.pick;
    const b = Buffer.alloc(2); b.writeUInt16LE(ban);
    return Buffer.concat([b, Buffer.from(picks), Buffer.from(reserve === null ? [0] : [1, reserve])]);
  }
  return Buffer.from(p.action.kind === "use" ? [0, p.action.move] : [1, p.action.slot]);
}

const sha256 = async (...parts: Uint8Array[]) => new Uint8Array(await crypto.subtle.digest("SHA-256", Buffer.concat(parts)));
const DOMAIN = Buffer.from("monomons:arena:v1");

export async function commitment(a: Arena, side: number, payload: Payload, salt: Uint8Array): Promise<Uint8Array> {
  const round = Buffer.alloc(2); round.writeUInt16LE(a.round);
  return sha256(DOMAIN, program.programId.toBuffer(), a.pk.toBuffer(), Uint8Array.from(a.rulesHash), round, Uint8Array.of(side), payloadBytes(payload), salt);
}

/** The committed payload and salt survive a reload, because the reveal needs both. */
const KEY = (a: Arena) => `monomons-commit:${a.pk.toBase58()}:${a.round}`;
export const stored = (a: Arena): { payload: Payload; salt: number[] } | null => {
  try { return JSON.parse(localStorage.getItem(KEY(a)) ?? "null"); } catch { return null; }
};

export const sideOf = (a: Arena, w: PublicKey) => (a.players[0].equals(w) ? 0 : a.players[1].equals(w) ? 1 : -1);

/** Commit now (the one Lock in click); the reveal follows by `autoReveal` once both sides have committed. */
export async function lockIn(w: Wallet, a: Arena, payload: Payload) {
  const side = sideOf(a, w.publicKey);
  const salt = crypto.getRandomValues(new Uint8Array(32));
  const hash = await commitment(a, side, payload, salt);
  localStorage.setItem(KEY(a), JSON.stringify({ payload, salt: Array.from(salt) }));
  try {
    return await send(w, [raw("commit", [meta(w.publicKey, false, true), meta(a.pk, true)], Buffer.from(hash))]);
  } catch (e) {
    localStorage.removeItem(KEY(a));
    throw e;
  }
}

/** Reveals what this wallet committed this round, when the match is waiting on it. Returns whether a reveal was sent. */
export async function autoReveal(w: Wallet, a: Arena): Promise<boolean> {
  const side = sideOf(a, w.publicKey);
  const saved = stored(a);
  if (side < 0 || !saved) return false;
  const mine = side as 0 | 1;
  const data = Buffer.concat([payloadBytes(saved.payload), Buffer.from(saved.salt)]);
  const keys = [meta(w.publicKey, false, true), meta(a.pk, true)];
  if (a.phase === "pickReveal" && !a.picked[mine] && saved.payload.type === "pick") await send(w, [raw("reveal_pick", [...keys, ...heroDefs(a)], data)], [], 600_000);
  else if (a.phase === "turnReveal" && !a.revealed[mine] && saved.payload.type === "turn") await send(w, [raw("reveal_turn", keys, data)], [], 600_000);
  else return false;
  return true;
}

export const chooseReplacement = (w: Wallet, a: Arena, slot: number) => send(w, [raw("choose_replacement", [meta(w.publicKey, false, true), meta(a.pk, true)], Buffer.from([slot]))]);
export const claimMatchTimeout = (w: Wallet, a: Arena) => send(w, [raw("claim_match_timeout", [meta(w.publicKey, false, true), meta(a.pk, true)])]);

// ---------- direct matches ----------
const mono = (k: PublicKey) => ata(k, PDA.monoMint);
/** `stake` is 0 for a free friendly, else one of the config's table stakes, in MONO a side. */
export async function createMatch(w: Wallet, opponent: PublicKey, bring: Character[], stake: number) {
  const nonce = bn(Math.floor(Math.random() * 2 ** 48));
  const arenaMatch = PDA.match(w.publicKey, nonce);
  const ix = await m.createMatch(nonce, opponent, PublicKey.default, bn(stake * UNIT)).accountsStrict({
    creator: w.publicKey, config: PDA.config, arenaMatch, escrow: PDA.matchEscrow(arenaMatch), monoMint: PDA.monoMint, creatorMono: mono(w.publicKey), tokenProgram: TOKEN.tokenProgram, systemProgram: SystemProgram.programId,
  }).remainingAccounts(chars(bring.map((c) => c.pk))).instruction();
  return send(w, [ix]);
}
export async function joinMatch(w: Wallet, a: Arena, bring: Character[]) {
  const ix = await m.joinMatch(PublicKey.default).accountsStrict({ joiner: w.publicKey, arenaMatch: a.pk, escrow: PDA.matchEscrow(a.pk), joinerMono: mono(w.publicKey), tokenProgram: TOKEN.tokenProgram }).remainingAccounts(chars(bring.map((c) => c.pk))).instruction();
  return send(w, [ix]);
}
export async function cancelMatch(w: Wallet, a: Arena) {
  const ix = await m.cancelMatch().accountsStrict({
    creator: w.publicKey, arenaMatch: a.pk, config: PDA.config, escrow: PDA.matchEscrow(a.pk), monoMint: PDA.monoMint, seasonVault: PDA.seasonVault, creatorMono: mono(w.publicKey), tokenProgram: TOKEN.tokenProgram,
  }).remainingAccounts(chars(a.bring[0].map((b) => b.character))).instruction();
  return send(w, [ix]);
}
/** A direct match always has an escrow to close; only a staked one pays out to the players' MONO. */
export const closeMatch = async (w: Wallet, a: Arena) =>
  send(w, [await m.closeMatch().accountsStrict({
    arenaMatch: a.pk, payer: a.payer, config: PDA.config, monoMint: PDA.monoMint, seasonVault: PDA.seasonVault, escrow: a.ranked ? null : PDA.matchEscrow(a.pk),
    mono0: a.stake > 0 ? mono(a.players[0]) : null, mono1: a.stake > 0 ? mono(a.players[1]) : null, tokenProgram: TOKEN.tokenProgram,
  }).remainingAccounts(chars([...a.bring[0], ...a.bring[1]].map((b) => b.character))).instruction()]);

export type Rated = { before: number[]; after: number[]; delta: number[]; repeat: boolean };
/** Rates a finished ranked match (anyone may), returning the MatchRated event, then closes it to unlock both brings. */
export async function settleRanked(w: Wallet, a: Arena): Promise<Rated | null> {
  let rated: Rated | null = null;
  if (!a.rated) {
    const sig = await send(w, [await m.rateMatch().accountsStrict({ arenaMatch: a.pk, profile0: PDA.rank(a.season, a.players[0]), profile1: PDA.rank(a.season, a.players[1]), leaderboard: PDA.leaderboard(a.season) }).instruction()], [], 600_000);
    const tx = await connection.getTransaction(sig, { commitment: "confirmed", maxSupportedTransactionVersion: 0 });
    const events = new BorshEventCoder(idl as any);
    for (const l of tx?.meta?.logMessages ?? []) {
      if (!l.startsWith("Program data: ")) continue;
      const ev = events.decode(l.slice("Program data: ".length));
      if (ev?.name.toLowerCase() === "matchrated") { const d = ev.data as any; rated = { before: d.before, after: d.after, delta: d.delta, repeat: d.repeat }; }
    }
  }
  await closeMatch(w, a);
  return rated;
}

// ---------- ranked ----------
export async function createProfile(w: Wallet, season: Season) {
  const ix = await m.createProfile().accountsStrict({ player: w.publicKey, season: PDA.season(season.id), profile: PDA.rank(season.id, w.publicKey), previous: PDA.rank((season.id + 65535) % 65536, w.publicKey), systemProgram: SystemProgram.programId }).instruction();
  return send(w, [ix]);
}

const WIDEN_SLOTS = 300, EXPIRE_SLOTS = 1500;
type Pools = [QEntry[], QEntry[], QEntry[]];
const eligible = (a: Pick2, b: QEntry) => !a.player.equals(b.player) && !a.recent.some((r) => r.eq(short8(b.player))) && !b.recent.some((r) => r.eq(short8(a.player)));
/** The first 8 bytes of a key, little-endian: what the program's recent-opponent ring stores. */
const short8 = (k: PublicKey) => new BN(k.toBytes().slice(0, 8), "le");
type Pick2 = { player: PublicKey; sinceSlot: number; recent: BN[] };
/** Port of `ranked::partner`: the oldest live eligible entry of the own bucket, else a neighbour once either side waited WIDEN_SLOTS. */
export function partner(e: Pick2, pools: Pools, now: number): QEntry | null {
  const live = (p: number) => pools[p].filter((x) => now <= x.sinceSlot + EXPIRE_SLOTS).sort((a, b) => a.sinceSlot - b.sinceSlot);
  const own = live(0).find((x) => eligible(e, x));
  if (own) return own;
  const waited = (x: Pick2) => now - x.sinceSlot > WIDEN_SLOTS;
  return [...live(1), ...live(2)].sort((a, b) => a.sinceSlot - b.sinceSlot).find((x) => eligible(e, x) && (waited(e) || waited(x))) ?? null;
}

const matchNonce = (season: number, n: BN) => new BN(1).shln(63).or(new BN(season).shln(40)).or(n);

export async function joinQueue(w: Wallet, s: Snapshot, bring: Character[]) {
  const season = s.season!, p = s.profile!;
  const bucket = bucketOf(p.rating);
  const slot = await connection.getSlot("confirmed");
  const pool = (b: number): QEntry[] => s.queues.find((q) => q.bucket === b && q.pk.equals(PDA.queue(season.id, b)))?.entries ?? [];
  const opp = partner({ player: w.publicKey, sinceSlot: slot, recent: p.recent }, [pool(bucket), pool((bucket + 255) % 256), pool(bucket + 1)], slot);
  const ix = await m.joinQueue(bucket, PublicKey.default).accountsStrict({
    player: w.publicKey, season: PDA.season(season.id), profile: p.pk, queue: PDA.queue(season.id, bucket), below: PDA.queue(season.id, (bucket + 255) % 256), above: PDA.queue(season.id, bucket + 1),
    opponent: opp ? PDA.rank(season.id, opp.player) : null, arenaMatch: opp ? PDA.match(w.publicKey, matchNonce(season.id, p.nonce)) : null, systemProgram: SystemProgram.programId,
  }).remainingAccounts(chars(bring.map((c) => c.pk))).instruction();
  await send(w, [ix], [], 1_400_000);
  return !!opp;
}

export async function leaveQueue(w: Wallet, s: Snapshot, q: Queue, e: QEntry) {
  const ix = await m.leaveQueue(w.publicKey).accountsStrict({ signer: w.publicKey, queue: q.pk, profile: PDA.rank(s.season!.id, e.player) }).remainingAccounts(chars(e.bring)).instruction();
  return send(w, [ix]);
}

// ---------- ascension ----------
export async function ascend(w: Wallet, main: Character, dup: Character) {
  const ix = await m.ascend().accountsStrict({ owner: w.publicKey, main: main.pk, dup: dup.pk, banner: dup.banner }).instruction();
  return send(w, [ix]);
}

export type { Brought, Profile };
