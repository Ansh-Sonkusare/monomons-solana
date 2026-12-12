// The v4 program client: PDAs, decoded account shapes, and one-pass chain reads for the screens.
import { AnchorProvider, Program, type Idl } from "@coral-xyz/anchor";
import BN from "bn.js";
import { LAMPORTS_PER_SOL, PublicKey } from "@solana/web3.js";
import { UNIT, ata, connection, short } from "./chain";
import idl from "../../idl/monomons-v4.json";

const readOnly = { publicKey: PublicKey.default, signTransaction: async <T,>(t: T) => t, signAllTransactions: async <T,>(t: T) => t };
export const program = new Program(idl as Idl, new AnchorProvider(connection, readOnly as never, { commitment: "confirmed" }));
const acc = program.account as Record<string, any>;

const pda = (...seeds: (Buffer | Uint8Array)[]) => PublicKey.findProgramAddressSync(seeds, program.programId)[0];
const u64 = (n: number) => new BN(n).toArrayLike(Buffer, "le", 8);
const u16 = (n: number) => new BN(n).toArrayLike(Buffer, "le", 2);
const s = (x: string) => Buffer.from(x);
export const PDA = {
  config: pda(s("config")),
  monoMint: pda(s("mono_mint")),
  seasonVault: pda(s("season_vault")),
  hero: (id: number) => pda(s("hero"), u16(id)),
  banner: (id: number) => pda(s("banner"), u64(id)),
  pity: (banner: PublicKey, w: PublicKey) => pda(s("pity"), banner.toBuffer(), w.toBuffer()),
  player: (w: PublicKey) => pda(s("player"), w.toBuffer()),
  enemy: (id: number) => pda(s("enemy"), u64(id)),
  battle: (c: PublicKey) => pda(s("battle"), c.toBuffer()),
  escrow: (b: PublicKey) => pda(s("battle_escrow"), b.toBuffer()),
  matchEscrow: (m: PublicKey) => pda(s("match_escrow"), m.toBuffer()),
  listing: (c: PublicKey) => pda(s("listing"), c.toBuffer()),
  pull: (key: PublicKey) => pda(s("pull"), key.toBuffer()),
  character: (pull: PublicKey, i: number) => pda(s("character"), pull.toBuffer(), Uint8Array.of(i)),
  loaner: (w: PublicKey, i: number) => pda(s("loaner"), w.toBuffer(), Uint8Array.of(i)),
  season: (id: number) => pda(s("season"), u16(id)),
  leaderboard: (id: number) => pda(s("leaderboard"), u16(id)),
  rank: (id: number, w: PublicKey) => pda(s("rank"), u16(id), w.toBuffer()),
  queue: (id: number, bucket: number) => pda(s("queue"), u16(id), Uint8Array.of(bucket)),
  username: (name: string) => pda(s("username"), s(name.toLowerCase())),
  cosmetic: (id: number) => pda(s("cosmetic"), Uint8Array.of(id)),
  wardrobe: (w: PublicKey) => pda(s("cosmetics"), w.toBuffer()),
  nameOf: (w: PublicKey) => pda(s("name_of"), w.toBuffer()),
  match: (creator: PublicKey, nonce: BN) => pda(s("match"), creator.toBuffer(), nonce.toArrayLike(Buffer, "le", 8)),
};
export const SLOT_HASHES = new PublicKey("SysvarS1otHashes111111111111111111111111111");
export const BANNER_ID = 1;
/** The premium banner: MONO only, higher 5★ odds, always the featured hero. */
export const PREMIUM_ID = 2;

export type Stars = 3 | 4 | 5;
const STARS: Record<string, Stars> = { three: 3, four: 4, five: 5 };
/** Anchor decodes an enum as `{ variant: {...} }`; this is the variant's name. */
export const variant = (e: object): string => Object.keys(e)[0];

export type Stats = { hp: number; atk: number; def: number; spd: number };
/** One effect, as Anchor decodes it: `{ damage: { pctAtk, ... } }`, `{ cleanse: {} }`, and so on. */
export type Effect = Record<string, Record<string, any>>;
export type Ability = { cooldown: number; cost: number; effects: Effect[] };
export type Kit = { basic: Ability; skill: Ability; burst: Ability };
export type Element = "fire" | "water" | "wind" | "earth" | "light" | "shadow";
export const ELEMENTS: Element[] = ["fire", "water", "wind", "earth", "light", "shadow"];
/** The program's CHART in bps: attacker row, defender column, in ELEMENTS order. */
export const CHART = [
  [10000, 7500, 15000, 10000, 10000, 10000], [15000, 10000, 10000, 7500, 10000, 10000], [7500, 10000, 10000, 15000, 10000, 10000],
  [10000, 15000, 7500, 10000, 10000, 10000], [10000, 10000, 10000, 10000, 10000, 15000], [10000, 10000, 10000, 10000, 15000, 10000],
];
export const matchup = (atk: Element, def: Element) => CHART[ELEMENTS.indexOf(atk)][ELEMENTS.indexOf(def)] / 10000;
/** One constellation level, as Anchor decodes it: `{ stat: { stat: {atk:{}}, bps } }`, `{ cooldown: {} }`, `{ energyCost: { amount } }`, `{ effectPct: { bps } }`. */
export type Bonus = Record<string, Record<string, any>>;
export type Hero = { id: number; stars: Stars; stats: Stats; kit: Kit; element: Element; constellations: Bonus[] };
export type Slot = { heroId: number; stars: Stars; supply: number; minted: number; burned: number };
export type Odds = { base5Bps: number; soft5: number; step5Bps: number; hard5: number; base4Bps: number; featuredBps: number };
export type Banner = { pk: PublicKey; id: number; price: number; startTs: number; endTs: number; featured: number | null; slots: Slot[]; pending: number; acceptsSoft: boolean; odds: Odds };
export type Pity = { sinceFive: number; sinceFour: number; guaranteed: boolean; inFlight: PublicKey | null };
/** A pull committed but not revealed: the randomness account it waits on and how long it has waited. */
export type PendingPull = { pull: PublicKey; randomness: PublicKey; count: number; pulledSlot: number };
export type Mod = { bps: number; turns: number };
export type Side = { hp: number; shield: number; energy: number; skillCd: number; stun: number; stunImmune: boolean; guarding: boolean; dotDmg: number; dotTurns: number; atk: Mod; def: Mod };
export type Duel = { sides: [Side, Side]; toMove: number; inExtraTurn: boolean; turns: number };
export type Mode = "pvp" | "pve";
export type Status = "open" | "active" | "awaitingRandomness" | "finished";
export const MAX_TURNS = 120;
export type Battle = {
  pk: PublicKey; mode: Mode; status: Status; challenger: PublicKey; challengerChar: PublicKey; opponent: PublicKey; opponentChar: PublicKey;
  target: PublicKey | null; enemy: PublicKey; wager: number; duel: Duel; deadlineSlot: number; pendingMove: string; pendingTargetSlot: number;
};
/** `reward` is the Stardust a win pays, before the player's monthly PvE cap. */
export type Enemy = { pk: PublicKey; enemyId: number; heroId: number; reward: number; maxStars: Stars };
export type Character = { pk: PublicKey; owner: PublicKey; banner: PublicKey; heroId: number; serial: number; listed: boolean; inBattle: boolean; constellation: number; loaner: boolean; soulbound: boolean };
export type Listing = { pk: PublicKey; seller: PublicKey; price: number; character: Character };
/** A wager table: MONO a side, and the rake on the pot before `rakeCap`. */
export type Table = { stake: number; rakeBps: number };
export type Config = { admin: PublicKey; treasury: PublicKey; usdcMint: PublicKey; monoPrice: number; starterGrant: number; resaleFeeBps: number; turnTimeoutSlots: number; loaners: number[] | null; tables: Table[]; rakeCap: number; pveCap: number;
  /** Shards a fused duplicate pays, by rarity 3★ / 4★ / 5★. */
  fuseReward: number[];
};
/** A cosmetic's price list. A price of 0 means it is not sold for that currency. */
export type CosmeticRec = { id: number; priceMono: number; priceShards: number };
/** The player record's soft currencies. Stardust and shards are counters, so they never leave the wallet. */
export type PlayerRec = { stardust: number; shards: number; pveWon: number; pvePeriod: number; missionsPeriod: number | null };
/** `claim_missions` and the PvE cap count in these 30-day periods. */
export const MONTH = 30 * 86_400;
export const period = (unixSecs: number) => Math.floor(unixSecs / MONTH);

export const HARD_FOUR = 10;
export const SOFT_FOUR = 9;

/** The program's `rate()`: bps chance at counter `n` (pulls since the last hit, this pull included). */
const rate = (n: number, base: number, soft: number, step: number, hard: number) => (n >= hard ? 10_000 : n >= soft ? Math.min(10_000, base + step * (n - soft + 1)) : base);
/** Chance, in percent, that the next single pull is a 5★ and that it is a 4★ or better. */
export const nextRates = (p: Pity | null, o: Odds) => {
  const five = rate((p?.sinceFive ?? 0) + 1, o.base5Bps, o.soft5, o.step5Bps, o.hard5);
  const four = rate((p?.sinceFour ?? 0) + 1, o.base4Bps, SOFT_FOUR, 5_100, HARD_FOUR);
  return { five: five / 100, fourUp: Math.min(100, (five + four) / 100) };
};

const toHero = ({ heroId, rarity, stats, kit, element, constellations }: any): Hero => ({ id: heroId, stars: STARS[variant(rarity)], stats, kit, element: variant(element) as Element, constellations });
const toBanner = (pk: PublicKey, a: any): Banner => ({
  pk, id: Number(a.bannerId), price: Number(a.price) / UNIT, startTs: Number(a.startTs), endTs: Number(a.endTs), featured: a.featured,
  slots: a.slots.slice(0, a.slotCount).map((x: any) => ({ heroId: x.heroId, stars: ([3, 4, 5] as const)[x.rarity], supply: x.supply, minted: x.minted, burned: x.burned })),
  pending: a.pending, acceptsSoft: a.acceptsSoft, odds: a.odds,
});
const toBattle = ({ publicKey, account: a }: any): Battle => ({
  ...a, pk: publicKey, mode: variant(a.mode), status: variant(a.status), wager: Number(a.wager) / UNIT, deadlineSlot: Number(a.deadlineSlot), pendingMove: variant(a.pendingMove), pendingTargetSlot: Number(a.pendingTargetSlot),
});
const toEnemy = ({ publicKey, account: a }: any): Enemy => ({
  pk: publicKey, enemyId: Number(a.enemyId), heroId: a.heroId, reward: Number(a.reward) / UNIT, maxStars: STARS[variant(a.maxRarity)],
});
const toChar = ({ publicKey, account }: any): Character => ({ ...account, pk: publicKey });

// ---------- 3v3 arena ----------
export type Phase = "open" | "pickCommit" | "pickReveal" | "turnCommit" | "turnReveal" | "replace" | "finished";
export type Brought = { character: PublicKey; heroId: number; constellation: number };
export type Snap = { heroId: number; element: Element; stats: Stats; kit: Kit };
export type Arena = {
  pk: PublicKey; phase: Phase; players: [PublicKey, PublicKey]; sessions: [PublicKey, PublicKey]; bring: [Brought[], Brought[]];
  picked: [boolean, boolean]; snaps: [Snap[], Snap[]];
  field: { team: [Side[], Side[]]; active: [number, number]; turn: number };
  round: number; committed: [boolean, boolean]; revealed: [boolean, boolean]; phaseStart: number; bank: [number, number]; rulesHash: number[];
  winner: number | null; nonce: BN; ranked: boolean; season: number; rated: boolean; payer: PublicKey; stake: number;
};
export const FREE_SLOTS = 25, REVEAL_SLOTS = 75;
const toArena = ({ publicKey, account: a }: any): Arena => ({
  pk: publicKey, phase: variant(a.phase) as Phase, players: a.players, sessions: a.sessions,
  bring: [0, 1].map((i) => a.bring[i].slice(0, a.bringLen[i]).map((b: any) => ({ character: b.character, heroId: b.heroId, constellation: b.constellation }))) as [Brought[], Brought[]],
  picked: [a.picks[0] !== null, a.picks[1] !== null], snaps: [a.snaps[0].map(toSnap), a.snaps[1].map(toSnap)],
  field: { team: a.field.team, active: a.field.active, turn: a.field.turn },
  round: a.round, committed: a.committed, revealed: [a.revealed[0] !== null, a.revealed[1] !== null], phaseStart: Number(a.phaseStart), bank: a.bank, rulesHash: a.rulesHash,
  winner: a.winner, nonce: a.nonce, ranked: a.ranked, season: a.season, rated: a.rated, payer: a.payer, stake: Number(a.stake) / UNIT,
});
const toSnap = (s: any): Snap => ({ heroId: s.heroId, element: variant(s.element) as Element, stats: s.stats, kit: s.kit });

export const TIERS = ["Bronze", "Silver", "Gold", "Platinum", "Diamond", "Master"] as const;
export type Tier = (typeof TIERS)[number];
/** The program's `rating::tier`. */
export const tierOf = (r: number): Tier => TIERS[r < 925 ? 0 : r < 1015 ? 1 : r < 1100 ? 2 : r < 1180 ? 3 : r < 1300 ? 4 : 5];
export const PROVISIONAL_GAMES = 10;
export const RATING_BUCKETS = 6;
export const bucketOf = (rating: number) => Math.min(Math.max(Math.floor((rating - 800) / 100), 0), RATING_BUCKETS - 1);
export type Season = { id: number; startTs: number; endTs: number };
export type Profile = { pk: PublicKey; player: PublicKey; rating: number; peak: number; games: number; wins: number; losses: number; draws: number; recent: BN[]; tierHeld: number; nonce: BN; queued: boolean; activeMatch: PublicKey | null };
export type QEntry = { player: PublicKey; sinceSlot: number; recent: BN[]; rating: number; bring: PublicKey[] };
export type Queue = { pk: PublicKey; bucket: number; entries: QEntry[] };
export type Row = { player: PublicKey; rating: number };

const toProfile = (pk: PublicKey, a: any): Profile => ({ pk, ...a });
const toQueue = ({ publicKey, account: a }: any): Queue => ({
  pk: publicKey, bucket: a.bucket,
  entries: a.entries.map((e: any) => ({ player: e.player, sinceSlot: Number(e.sinceSlot), recent: e.recent, rating: e.rating, bring: e.bring.slice(0, e.bringLen).map((b: any) => b.character) })),
});

/** One banner with this wallet's pity on it and its unrevealed pull, if any. */
export type Summonable = { banner: Banner; pity: Pity | null; pending: PendingPull | null };
export type Snapshot = {
  matches: Arena[]; season: Season | null; profile: Profile | null; board: Row[]; queues: Queue[];
  slot: number; config: Config | null; heroes: Map<number, Hero>; banners: Summonable[];
  characters: Map<string, Character>; mine: Character[]; listings: Listing[]; enemies: Enemy[]; battles: Battle[];
  registered: boolean; player: PlayerRec | null; sol: number; mono: number; usdc: number;
  /** Claimed names by wallet (base58). */
  names: Map<string, string>;
  /** Every cosmetic the admin has created, and the ids this wallet owns (its wardrobe bitset). */
  cosmetics: CosmeticRec[]; owned: Set<number>;
};
/** A player's claimed name, else their short address. */
export const who = (s: Snapshot | null | undefined, k: PublicKey) => s?.names.get(k.toBase58()) ?? short(k);
/** The banner a character was minted on, for its deck supply. */
export const bannerOf = (s: Snapshot, c: Character) => s.banners.find((b) => b.banner.pk.equals(c.banner))?.banner;

const tokenUi = async (k: PublicKey) => {
  const info = await connection.getTokenAccountBalance(k).catch(() => null);
  return info ? Number(info.value.amount) / UNIT : 0;
};

async function loadBanner(id: number, me: PublicKey | null): Promise<Summonable | null> {
  const pk = PDA.banner(id);
  const [raw, pityRaw] = await Promise.all([acc.banner.fetchNullable(pk), me ? acc.pity.fetchNullable(PDA.pity(pk, me)) : null]);
  if (!raw) return null;
  const pity: Pity | null = pityRaw && { ...pityRaw.track, inFlight: pityRaw.inFlight };
  const pull = pity?.inFlight ? await acc.pull.fetchNullable(pity.inFlight) : null;
  const pending = pull && pity?.inFlight ? { pull: pity.inFlight, randomness: pull.randomness, count: pull.count, pulledSlot: Number(pull.pulledSlot) } : null;
  return { banner: toBanner(pk, raw), pity, pending };
}

/** Everything the screens read, in one pass. The program's accounts are few enough locally and on devnet to fetch whole. */
export async function load(me: PublicKey | null): Promise<Snapshot> {
  const configRaw = await acc.config.fetchNullable(PDA.config);
  const [slot, heroesRaw, banners, charsRaw, listingsRaw, enemiesRaw, battlesRaw, matchesRaw, seasonsRaw, queuesRaw, namesRaw, cosmeticsRaw] = await Promise.all([
    connection.getSlot(), acc.heroDef.all(), Promise.all([BANNER_ID, PREMIUM_ID].map((id) => loadBanner(id, me))), acc.character.all(), acc.listing.all(), acc.enemy.all(), acc.battle.all(),
    acc.match.all(), acc.season.all(), acc.queue.all(), acc.username.all(), acc.cosmetic.all(),
  ]);
  const now = Date.now() / 1000;
  const seasons: Season[] = seasonsRaw.map(({ account: a }: any) => ({ id: a.id, startTs: Number(a.startTs), endTs: Number(a.endTs) })).sort((a: Season, b: Season) => b.id - a.id);
  const season = seasons.find((x) => x.startTs <= now && now < x.endTs) ?? seasons[0] ?? null;
  const [profileRaw, boardRaw] = season
    ? await Promise.all([me ? acc.rankedProfile.fetchNullable(PDA.rank(season.id, me)) : null, acc.leaderboard.fetchNullable(PDA.leaderboard(season.id))])
    : [null, null];
  const characters = new Map<string, Character>(charsRaw.map((c: any) => [c.publicKey.toBase58(), toChar(c)]));
  const listings: Listing[] = listingsRaw.flatMap(({ publicKey, account }: any) => {
    const character = [...characters.values()].find((c) => PDA.listing(c.pk).equals(publicKey));
    return character ? [{ pk: publicKey, seller: account.seller, price: Number(account.price) / UNIT, character }] : [];
  });
  const config: Config | null = configRaw && {
    ...configRaw, monoPrice: Number(configRaw.monoPrice) / UNIT, starterGrant: Number(configRaw.starterGrant) / UNIT, turnTimeoutSlots: Number(configRaw.turnTimeoutSlots),
    tables: configRaw.tables.map((t: any) => ({ stake: Number(t.stake) / UNIT, rakeBps: t.rakeBps })), rakeCap: Number(configRaw.rakeCap) / UNIT, pveCap: Number(configRaw.pveCap) / UNIT,
  };
  const snap: Snapshot = {
    slot, config, heroes: new Map(heroesRaw.map(({ account }: any) => [account.heroId, toHero(account)])),
    banners: banners.filter((b): b is Summonable => b !== null),
    characters, listings, enemies: enemiesRaw.map(toEnemy).sort((a: Enemy, b: Enemy) => a.enemyId - b.enemyId), battles: battlesRaw.map(toBattle),
    mine: me ? [...characters.values()].filter((c) => c.owner.equals(me)) : [],
    registered: false, player: null, sol: 0, mono: 0, usdc: 0,
    matches: matchesRaw.map(toArena), season, profile: profileRaw && season && me ? toProfile(PDA.rank(season.id, me), profileRaw) : null,
    board: boardRaw ? boardRaw.rows.map((r: any) => ({ player: r.player, rating: r.rating })) : [], queues: queuesRaw.map(toQueue),
    names: new Map(namesRaw.map(({ account: a }: any) => [a.owner.toBase58(), a.name])),
    cosmetics: cosmeticsRaw.map(({ account: a }: any) => ({ id: a.id, priceMono: Number(a.priceMono) / UNIT, priceShards: Number(a.priceShards) })).sort((x: CosmeticRec, y: CosmeticRec) => x.id - y.id),
    owned: new Set<number>(),
  };
  if (me) {
    const [player, sol, mono, usdc, wardrobe] = await Promise.all([
      acc.player.fetchNullable(PDA.player(me)), connection.getBalance(me),
      tokenUi(ata(me, PDA.monoMint)), config ? tokenUi(ata(me, config.usdcMint)) : 0, acc.wardrobe.fetchNullable(PDA.wardrobe(me)),
    ]);
    const rec: PlayerRec | null = player && {
      stardust: Number(player.stardust) / UNIT, shards: Number(player.shards), pveWon: Number(player.pveWon) / UNIT, pvePeriod: player.pvePeriod, missionsPeriod: player.missionsPeriod,
    };
    snap.owned = new Set<number>(wardrobe ? Array.from({ length: 256 }, (_, i) => i).filter((i) => wardrobe.owned[i >> 3] & (1 << (i & 7))) : []);
    Object.assign(snap, { registered: player !== null, player: rec, sol: sol / LAMPORTS_PER_SOL, mono, usdc });
  }
  return snap;
}
