// Initializes the v4 program on the cluster and seeds it: heroes, banners 1 and 2, PvE enemies, cosmetics, fuse reward, loaners, season 1.
// Idempotent: every step checks the chain first. Admin = ANCHOR_WALLET. USDC_MINT picks the USDC mint at initialize;
// without it, setup creates a 6-decimal test mint that the admin can mint from (what the suite uses to fund its wallets).
// The roster and economy numbers come from scripts/localnet/v4.mjs, the same data the local seed uses.
import { PublicKey, SystemProgram } from "@solana/web3.js";
import { createAssociatedTokenAccountIdempotentInstruction, createMint } from "@solana/spl-token";
import { ENEMIES, FEATURED, FUSE_REWARD, LOANERS, MAIN_ODDS, PREMIUM, PVE_CAP, RAKE_CAP, ROSTER, SEASON, SUPPLY, TABLES } from "../localnet/v4.mjs";
import { PDA, TOKEN, acct, admin, ata, bn, connection, ID, m, send } from "./lib.ts";

const log = (...a: unknown[]) => console.log("[setup]", ...a);
const exists = async (k: PublicKey) => (await connection.getAccountInfo(k)) !== null;
const MONO = 1_000_000;
const heroAccounts = (ids: number[]) => ids.map((id) => ({ pubkey: PDA.hero(id), isWritable: true, isSigner: false }));
const heroInput = (h: any) => ({ rarity: h.rarity, stats: h.stats, kit: h.kit, constellations: h.constellations, element: h.element });
const adminSend = (ix: any) => send([ix], [admin]);

console.log(`cluster ${connection.rpcEndpoint} program ${ID.toBase58()} admin ${admin.publicKey.toBase58()}`);
if (!(await connection.getAccountInfo(ID))?.executable) throw new Error("the program is not deployed at this id on this cluster");

if (!(await exists(PDA.config))) {
  const usdcMint = process.env.USDC_MINT ? new PublicKey(process.env.USDC_MINT) : await createMint(connection, admin, admin.publicKey, null, 6);
  const treasury = ata(admin.publicKey, usdcMint);
  await send([createAssociatedTokenAccountIdempotentInstruction(admin.publicKey, treasury, admin.publicKey, usdcMint)], [admin]);
  const tables = TABLES.map(([stake, rakeBps]: number[]) => ({ stake: bn(stake * MONO), rakeBps }));
  await adminSend(await m.initialize(bn(100_000), bn(0), 500, bn(150), bn(PVE_CAP * MONO), tables, bn(RAKE_CAP * MONO))
    .accountsStrict({ admin: admin.publicKey, config: PDA.config, monoMint: PDA.monoMint, seasonVault: PDA.seasonVault, usdcMint, treasury, tokenProgram: TOKEN.tokenProgram, systemProgram: SystemProgram.programId }).instruction());
  log("initialized with USDC mint", usdcMint.toBase58());
}
const config = await acct("config").fetch(PDA.config);
if (!config.admin.equals(admin.publicKey)) throw new Error(`config admin is ${config.admin.toBase58()}, not ANCHOR_WALLET`);
log("USDC mint", config.usdcMint.toBase58(), "treasury", config.treasury.toBase58());

async function createHero(h: any) {
  if (await exists(PDA.hero(h.id))) return;
  await adminSend(await m.createHero(h.id, heroInput(h)).accountsStrict({ admin: admin.publicKey, config: PDA.config, hero: PDA.hero(h.id), systemProgram: SystemProgram.programId }).instruction());
}
for (const h of ROSTER) await createHero(h);
log("heroes", ROSTER.length);

const day = 86_400;
const now = Math.floor(Date.now() / 1000);
async function createBanner(id: number, input: any) {
  if (await exists(PDA.banner(id))) return;
  await adminSend(await m.createBanner(bn(id), input).accountsStrict({ admin: admin.publicKey, config: PDA.config, banner: PDA.banner(id), systemProgram: SystemProgram.programId })
    .remainingAccounts(heroAccounts(ROSTER.map((h: any) => h.id))).instruction());
  log("banner", id);
}
const slots = ROSTER.map((h: any) => ({ heroId: h.id, supply: SUPPLY[h.id as keyof typeof SUPPLY] }));
await createBanner(1, { price: bn(10 * MONO), startTs: bn(now - day), endTs: bn(now + 365 * day), featured: FEATURED, slots, odds: MAIN_ODDS, acceptsSoft: true });
await createBanner(PREMIUM.id, { price: bn(PREMIUM.price * MONO), startTs: bn(now - day), endTs: bn(now + 365 * day), featured: PREMIUM.featured, slots, odds: PREMIUM.odds, acceptsSoft: false });

for (const e of ENEMIES) {
  await createHero(e.hero);
  if (await exists(PDA.enemy(e.enemyId))) continue;
  await adminSend(await m.createEnemy(bn(e.enemyId), e.hero.id, bn(e.reward * MONO), e.maxRarity)
    .accountsStrict({ admin: admin.publicKey, config: PDA.config, hero: PDA.hero(e.hero.id), enemy: PDA.enemy(e.enemyId), systemProgram: SystemProgram.programId }).instruction());
}
log("enemies", ENEMIES.length);

for (const [id, mono, shards] of [[1, 60, 250], [2, 25, 100], [3, 0, 600]]) {
  if (await exists(PDA.cosmetic(id))) continue;
  await adminSend(await m.createCosmetic(id, bn(mono * MONO), bn(shards)).accountsStrict({ admin: admin.publicKey, config: PDA.config, cosmetic: PDA.cosmetic(id), systemProgram: SystemProgram.programId }).instruction());
}
if ((config.fuseReward as number[]).every((r) => r === 0)) {
  await adminSend(await m.setFuseReward(FUSE_REWARD).accountsStrict({ admin: admin.publicKey, config: PDA.config }).instruction());
  log("fuse reward", FUSE_REWARD.join(", "));
}
if (!config.loaners) {
  await adminSend(await m.setLoaners(LOANERS).accountsStrict({ admin: admin.publicKey, config: PDA.config }).remainingAccounts(LOANERS.map((id: number) => ({ pubkey: PDA.hero(id), isWritable: false, isSigner: false }))).instruction());
  log("loaners", LOANERS.join(", "));
}
if (!(await exists(PDA.season(SEASON)))) {
  await adminSend(await m.createSeason(SEASON, bn(now - day), bn(now + 56 * day))
    .accountsStrict({ admin: admin.publicKey, config: PDA.config, season: PDA.season(SEASON), leaderboard: PDA.leaderboard(SEASON), systemProgram: SystemProgram.programId }).instruction());
  log("season", SEASON);
}
log("done");
