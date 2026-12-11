// Shared by seed-v4.mjs and fixtures-v4.mjs: v4 PDAs and the DESIGN-v4 section 4 roster as Anchor-encoded values.
import { createRequire } from "node:module";
import { readFileSync, writeFileSync, existsSync, mkdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import path from "node:path";

export const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const require = createRequire(path.join(ROOT, "app/package.json"));
export const anchor = require("@coral-xyz/anchor");
export const web3 = require("@solana/web3.js");
export const spl = require("@solana/spl-token");
export const BN = require("bn.js");
export const idl = JSON.parse(readFileSync(path.join(ROOT, "idl/monomons-v4.json"), "utf8"));
export const PROGRAM_ID = new web3.PublicKey(idl.address);
export const coder = new anchor.BorshAccountsCoder(idl);

const u64 = (n) => new BN(n).toArrayLike(Buffer, "le", 8);
const u16 = (n) => new BN(n).toArrayLike(Buffer, "le", 2);
const pda = (...seeds) => web3.PublicKey.findProgramAddressSync(seeds, PROGRAM_ID);
export const PDA = {
  config: pda(Buffer.from("config"))[0],
  monoMint: pda(Buffer.from("mono_mint"))[0],
  arenaVault: pda(Buffer.from("arena_vault"))[0],
  hero: (id) => pda(Buffer.from("hero"), u16(id))[0],
  banner: (id) => pda(Buffer.from("banner"), u64(id))[0],
  enemy: (id) => pda(Buffer.from("enemy"), u64(id))[0],
  character: (pull, i) => pda(Buffer.from("character"), pull.toBuffer(), Buffer.from([i])),
};

export const keypair = (file) => {
  mkdirSync(path.dirname(file), { recursive: true });
  if (!existsSync(file)) writeFileSync(file, JSON.stringify(Array.from(web3.Keypair.generate().secretKey)));
  return web3.Keypair.fromSecretKey(Uint8Array.from(JSON.parse(readFileSync(file, "utf8"))));
};
export const KEYS = path.join(ROOT, "scripts/localnet/.keys");

// ---- effects ----
const N = { none: {} };
const dmg = (p, pierce = 0, ls = 0) => ({ damage: { pctAtk: p, pierceBps: pierce * 100, lifestealBps: ls * 100 } });
const dot = (p, t) => ({ dot: { pctAtk: p, turns: t } });
const heal = (p) => ({ heal: { pctMaxHp: p } });
const shield = (p) => ({ shield: { pctMaxHp: p } });
const STUN = { stun: { turns: 1 } };
const ME = { me: {} }, FOE = { foe: {} };
const mod = (target, stat, pct, turns) => ({ modify: { target, stat: { [stat]: {} }, bps: pct * 100, turns } });
const en = (target, amount) => ({ energy: { target, amount } });
const CLEANSE = { cleanse: {} }, EXTRA = { extraTurn: {} };
const fill = (e) => [...e, N, N, N].slice(0, 3);
const ability = (cooldown, cost, e) => ({ cooldown, cost, effects: fill(e) });
const kit = (skill, burst, basic) => ({ basic: ability(0, 0, basic), skill: ability(skill[0], 0, skill[1]), burst: ability(0, burst[0], burst[1]) });
const st = (hp, atk, def, spd) => ({ hp, atk, def, spd });

const R = { 5: { five: {} }, 4: { four: {} }, 3: { three: {} } };
const hero = (id, stars, stats, k) => ({ id, stars, rarity: R[stars], stats, kit: k });

export const ROSTER = [
  hero(101, 5, st(130, 24, 14, 16), kit([2, [dmg(80), dot(40, 3)]], [80, [dmg(150), dot(80, 3)]], [dmg(70), dot(15, 2)])),
  hero(102, 5, st(175, 17, 26, 9), kit([3, [shield(25), mod(ME, "def", 40, 2)]], [100, [dmg(120), STUN, shield(20)]], [dmg(90), shield(5)])),
  hero(103, 5, st(112, 28, 10, 24), kit([2, [dmg(70), EXTRA]], [70, [dmg(220, 50)]], [dmg(90, 20)])),
  hero(104, 5, st(145, 19, 17, 15), kit([3, [heal(25), CLEANSE]], [80, [dmg(110), en(FOE, -50), mod(FOE, "atk", -30, 2)]], [dmg(90, 0, 30)])),
  hero(201, 4, st(140, 22, 9, 12), kit([2, [dmg(160), mod(ME, "def", -30, 2)]], [60, [dmg(120, 0, 50)]], [dmg(95, 0, 15)])),
  hero(202, 4, st(118, 18, 12, 16), kit([2, [mod(FOE, "def", -35, 2), dmg(60)]], [80, [dmg(130, 30), mod(FOE, "atk", -25, 2)]], [dmg(80), mod(FOE, "def", -10, 1)])),
  hero(203, 4, st(115, 20, 11, 19), kit([3, [dmg(90, 100)]], [70, [dmg(80), dot(50, 3)]], [dmg(85, 30)])),
  hero(204, 4, st(135, 16, 14, 14), kit([2, [dot(60, 2), heal(10)]], [80, [heal(30), CLEANSE, shield(15)]], [dmg(60), dot(15, 2)])),
  hero(205, 4, st(150, 17, 16, 11), kit([3, [shield(20), mod(ME, "atk", 30, 2)]], [90, [dmg(130), STUN]], [dmg(85), shield(5)])),
  hero(206, 4, st(112, 19, 11, 20), kit([2, [dmg(80), en(FOE, -30), en(ME, 30)]], [60, [dmg(100), EXTRA]], [dmg(85), en(FOE, -10)])),
  hero(301, 3, st(92, 14, 9, 13), kit([2, [dot(50, 2), dmg(50)]], [100, [dmg(150)]], [dmg(80), dot(10, 1)])),
  hero(302, 3, st(120, 9, 16, 5), kit([3, [shield(20)]], [100, [dmg(100), shield(20)]], [dmg(80), shield(5)])),
  hero(303, 3, st(88, 11, 9, 16), kit([3, [mod(FOE, "atk", -20, 2)]], [100, [dmg(60), STUN]], [dmg(85), mod(FOE, "atk", -10, 1)])),
  hero(304, 3, st(100, 16, 10, 8), kit([2, [dmg(140), mod(ME, "def", -20, 1)]], [100, [dmg(180)]], [dmg(110), mod(ME, "def", -10, 1)])),
  hero(305, 3, st(96, 10, 10, 14), kit([3, [heal(15)]], [100, [heal(20), CLEANSE]], [dmg(80), heal(3)])),
  hero(306, 3, st(90, 12, 9, 17), kit([3, [dmg(60), mod(ME, "atk", 20, 2)]], [100, [dmg(90), en(FOE, -40)]], [dmg(85), en(ME, 10)])),
];

/** Deck stock per hero on banner 1. 5★ 101 is the featured hero. */
export const SUPPLY = { 101: 8, 102: 12, 103: 12, 104: 12, 201: 30, 202: 30, 203: 30, 204: 30, 205: 30, 206: 30, 301: 80, 302: 80, 303: 80, 304: 80, 305: 80, 306: 80 };
export const FEATURED = 101;

/** PvE opponents: HeroDefs on no banner (ids 9xx) plus the economics `create_enemy` takes. */
export const ENEMIES = [
  { enemyId: 1, hero: hero(901, 3, st(100, 12, 10, 8), kit([3, [heal(15)]], [100, [dmg(120)]], [dmg(100)])), rewardBps: 5000, minWager: 5, maxWager: 20, maxRarity: R[3] },
  { enemyId: 2, hero: hero(902, 3, st(95, 13, 9, 16), kit([2, [dmg(60), mod(FOE, "def", -20, 2)]], [100, [dmg(100), STUN]], [dmg(100)])), rewardBps: 6000, minWager: 5, maxWager: 30, maxRarity: R[4] },
  { enemyId: 3, hero: hero(903, 4, st(150, 15, 22, 6), kit([3, [shield(25), mod(ME, "def", 40, 2)]], [80, [dmg(120), STUN]], [dmg(90), shield(5)])), rewardBps: 8000, minWager: 10, maxWager: 40, maxRarity: R[5] },
  { enemyId: 4, hero: hero(904, 5, st(170, 22, 16, 14), kit([2, [dmg(80), dot(40, 3)]], [80, [dmg(150), dot(80, 3)]], [dmg(100)])), rewardBps: 10000, minWager: 10, maxWager: 50, maxRarity: R[5] },
];
