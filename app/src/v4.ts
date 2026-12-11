// The v4 program client: PDAs, decoded account shapes, and one-pass chain reads for the screens.
import { AnchorProvider, Program, type Idl } from "@coral-xyz/anchor";
import BN from "bn.js";
import { LAMPORTS_PER_SOL, PublicKey } from "@solana/web3.js";
import { UNIT, ata, connection } from "./chain";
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
  arenaVault: pda(s("arena_vault")),
  hero: (id: number) => pda(s("hero"), u16(id)),
  banner: (id: number) => pda(s("banner"), u64(id)),
  pity: (banner: PublicKey, w: PublicKey) => pda(s("pity"), banner.toBuffer(), w.toBuffer()),
  player: (w: PublicKey) => pda(s("player"), w.toBuffer()),
  listing: (c: PublicKey) => pda(s("listing"), c.toBuffer()),
  pull: (key: PublicKey) => pda(s("pull"), key.toBuffer()),
  character: (pull: PublicKey, i: number) => pda(s("character"), pull.toBuffer(), Uint8Array.of(i)),
  loaner: (w: PublicKey, i: number) => pda(s("loaner"), w.toBuffer(), Uint8Array.of(i)),
};
export const SLOT_HASHES = new PublicKey("SysvarS1otHashes111111111111111111111111111");
export const BANNER_ID = 1;

export type Stars = 3 | 4 | 5;
const STARS: Record<string, Stars> = { three: 3, four: 4, five: 5 };
/** Anchor decodes an enum as `{ variant: {...} }`; this is the variant's name. */
export const variant = (e: object): string => Object.keys(e)[0];

export type Stats = { hp: number; atk: number; def: number; spd: number };
/** One effect, as Anchor decodes it: `{ damage: { pctAtk, ... } }`, `{ cleanse: {} }`, and so on. */
export type Effect = Record<string, Record<string, any>>;
export type Ability = { cooldown: number; cost: number; effects: Effect[] };
export type Kit = { basic: Ability; skill: Ability; burst: Ability };
export type Hero = { id: number; stars: Stars; stats: Stats; kit: Kit };
export type Slot = { heroId: number; stars: Stars; supply: number; minted: number };
export type Banner = { pk: PublicKey; id: number; price: number; startTs: number; endTs: number; featured: number | null; slots: Slot[]; pending: number };
export type Pity = { sinceFive: number; sinceFour: number; guaranteed: boolean; inFlight: PublicKey | null };
export type Character = { pk: PublicKey; owner: PublicKey; banner: PublicKey; heroId: number; serial: number; listed: boolean; inBattle: boolean };
export type Listing = { pk: PublicKey; seller: PublicKey; price: number; character: Character };
export type Config = { admin: PublicKey; treasury: PublicKey; usdcMint: PublicKey; monoPrice: number; starterGrant: number; resaleFeeBps: number; battleFeeBps: number; turnTimeoutSlots: number; loaners: number[] | null };

export const HARD_FIVE = 90;
export const HARD_FOUR = 10;

const toHero = ({ heroId, rarity, stats, kit }: any): Hero => ({ id: heroId, stars: STARS[variant(rarity)], stats, kit });
const toBanner = (pk: PublicKey, a: any): Banner => ({
  pk, id: Number(a.bannerId), price: Number(a.price) / UNIT, startTs: Number(a.startTs), endTs: Number(a.endTs), featured: a.featured,
  slots: a.slots.slice(0, a.slotCount).map((x: any) => ({ heroId: x.heroId, stars: ([3, 4, 5] as const)[x.rarity], supply: x.supply, minted: x.minted })),
  pending: a.pending,
});
const toChar = ({ publicKey, account }: any): Character => ({ ...account, pk: publicKey });

export type Snapshot = {
  slot: number; config: Config | null; heroes: Map<number, Hero>; banner: Banner | null; pity: Pity | null;
  characters: Map<string, Character>; mine: Character[]; listings: Listing[];
  registered: boolean; sol: number; mono: number; usdc: number;
};

const tokenUi = async (k: PublicKey) => {
  const info = await connection.getTokenAccountBalance(k).catch(() => null);
  return info ? Number(info.value.amount) / UNIT : 0;
};

/** Everything the screens read, in one pass. The program's accounts are few enough locally and on devnet to fetch whole. */
export async function load(me: PublicKey | null): Promise<Snapshot> {
  const configRaw = await acc.config.fetchNullable(PDA.config);
  const bannerPk = PDA.banner(BANNER_ID);
  const [slot, heroesRaw, bannerRaw, charsRaw, listingsRaw, pityRaw] = await Promise.all([
    connection.getSlot(), acc.heroDef.all(), acc.banner.fetchNullable(bannerPk), acc.character.all(), acc.listing.all(),
    me ? acc.pity.fetchNullable(PDA.pity(bannerPk, me)) : null,
  ]);
  const characters = new Map<string, Character>(charsRaw.map((c: any) => [c.publicKey.toBase58(), toChar(c)]));
  const listings: Listing[] = listingsRaw.flatMap(({ publicKey, account }: any) => {
    const character = [...characters.values()].find((c) => PDA.listing(c.pk).equals(publicKey));
    return character ? [{ pk: publicKey, seller: account.seller, price: Number(account.price) / UNIT, character }] : [];
  });
  const config: Config | null = configRaw && {
    ...configRaw, monoPrice: Number(configRaw.monoPrice) / UNIT, starterGrant: Number(configRaw.starterGrant) / UNIT, turnTimeoutSlots: Number(configRaw.turnTimeoutSlots),
  };
  const snap: Snapshot = {
    slot, config, heroes: new Map(heroesRaw.map(({ account }: any) => [account.heroId, toHero(account)])),
    banner: bannerRaw && toBanner(bannerPk, bannerRaw),
    pity: pityRaw && { ...pityRaw.track, inFlight: pityRaw.inFlight },
    characters, listings,
    mine: me ? [...characters.values()].filter((c) => c.owner.equals(me)) : [],
    registered: false, sol: 0, mono: 0, usdc: 0,
  };
  if (me) {
    const [player, sol, mono, usdc] = await Promise.all([
      connection.getAccountInfo(PDA.player(me)), connection.getBalance(me),
      tokenUi(ata(me, PDA.monoMint)), config ? tokenUi(ata(me, config.usdcMint)) : 0,
    ]);
    Object.assign(snap, { registered: player !== null, sol: sol / LAMPORTS_PER_SOL, mono, usdc });
  }
  return snap;
}
