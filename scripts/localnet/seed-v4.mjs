// Seeds a local validator with the v4 program, heroes and banner 1, and a registered demo player.
//   node scripts/localnet/seed-v4.mjs [rpc]      (default http://127.0.0.1:8899)
// Idempotent: every step checks the chain first.
import { execFileSync } from "node:child_process";
import path from "node:path";
import { writeFileSync } from "node:fs";
import { ROOT, KEYS, PROGRAM_ID, PDA, ROSTER, ENEMIES, PVE_CAP, TABLES, RAKE_CAP, SUPPLY, FEATURED, MAIN_ODDS, PREMIUM, LOANERS, SEASON, idl, anchor, web3, spl, BN, keypair } from "./v4.mjs";

const rpc = process.argv[2] ?? "http://127.0.0.1:8899";
const conn = new web3.Connection(rpc, "confirmed");
const admin = keypair(path.join(KEYS, "admin.json"));
const demo = keypair(path.join(KEYS, "demo-player.json"));
const rival = keypair(path.join(KEYS, "demo-rival.json"));
const program = new anchor.Program(idl, new anchor.AnchorProvider(conn, new anchor.Wallet(admin), { commitment: "confirmed" }));
const exists = async (k) => (await conn.getAccountInfo(k)) !== null;
const log = (...a) => console.log("[seed-v4]", ...a);

async function fund(kp, sol) {
  if ((await conn.getBalance(kp.publicKey)) >= sol * web3.LAMPORTS_PER_SOL / 2) return;
  const sig = await conn.requestAirdrop(kp.publicKey, sol * web3.LAMPORTS_PER_SOL);
  await conn.confirmTransaction(sig, "confirmed");
}
for (const [kp, sol] of [[admin, 100], [demo, 10], [rival, 10]]) await fund(kp, sol);

const info = await conn.getAccountInfo(new web3.PublicKey(idl.address));
if (!info?.executable) {
  log("deploying monomons_v4");
  const bin = process.env.V4_SO ?? path.join(ROOT, "target/deploy/monomons_v4.so");
  execFileSync("solana", ["program", "deploy", bin, "--program-id", path.join(ROOT, "keys/v4/program.json"), "-u", rpc, "-k", path.join(KEYS, "admin.json")], { stdio: "inherit" });
}

let usdcMint, treasury;
if (!(await exists(PDA.config))) {
  log("initialize");
  usdcMint = await spl.createMint(conn, admin, admin.publicKey, null, 6);
  treasury = (await spl.getOrCreateAssociatedTokenAccount(conn, admin, usdcMint, admin.publicKey)).address;
  const tables = TABLES.map(([stake, rakeBps]) => ({ stake: new BN(stake * 1_000_000), rakeBps }));
  await program.methods.initialize(new BN(100_000), new BN(0), 500, new BN(150), new BN(PVE_CAP * 1_000_000), tables, new BN(RAKE_CAP * 1_000_000))
    .accountsStrict({ admin: admin.publicKey, config: PDA.config, monoMint: PDA.monoMint, seasonVault: PDA.seasonVault, usdcMint, treasury, tokenProgram: spl.TOKEN_PROGRAM_ID, systemProgram: web3.SystemProgram.programId }).rpc();
}
let config = await program.account.config.fetch(PDA.config);
usdcMint = config.usdcMint;

for (const h of ROSTER) {
  if (await exists(PDA.hero(h.id))) continue;
  await program.methods.createHero(h.id, { rarity: h.rarity, stats: h.stats, kit: h.kit, constellations: h.constellations, element: h.element }).accountsStrict({ admin: admin.publicKey, config: PDA.config, hero: PDA.hero(h.id), systemProgram: web3.SystemProgram.programId }).rpc();
  log("hero", h.id);
}

if (!(await exists(PDA.banner(1)))) {
  const now = Math.floor(Date.now() / 1000);
  const input = {
    price: new BN(10_000_000), startTs: new BN(now - 86_400), endTs: new BN(now + 365 * 86_400), featured: FEATURED,
    slots: ROSTER.map((h) => ({ heroId: h.id, supply: SUPPLY[h.id] })), odds: MAIN_ODDS, acceptsSoft: true,
  };
  await program.methods.createBanner(new BN(1), input).accountsStrict({ admin: admin.publicKey, config: PDA.config, banner: PDA.banner(1), systemProgram: web3.SystemProgram.programId })
    .remainingAccounts(ROSTER.map((h) => ({ pubkey: PDA.hero(h.id), isWritable: true, isSigner: false }))).rpc();
  log("banner 1");
}
if (!(await exists(PDA.banner(PREMIUM.id)))) {
  const now = Math.floor(Date.now() / 1000);
  const input = {
    price: new BN(PREMIUM.price * 1_000_000), startTs: new BN(now - 86_400), endTs: new BN(now + 14 * 86_400), featured: PREMIUM.featured,
    slots: ROSTER.map((h) => ({ heroId: h.id, supply: SUPPLY[h.id] })), odds: PREMIUM.odds, acceptsSoft: false,
  };
  await program.methods.createBanner(new BN(PREMIUM.id), input).accountsStrict({ admin: admin.publicKey, config: PDA.config, banner: PDA.banner(PREMIUM.id), systemProgram: web3.SystemProgram.programId })
    .remainingAccounts(ROSTER.map((h) => ({ pubkey: PDA.hero(h.id), isWritable: true, isSigner: false }))).rpc();
  log("premium banner", PREMIUM.id);
}

for (const e of ENEMIES) {
  const h = e.hero;
  if (!(await exists(PDA.hero(h.id)))) {
    await program.methods.createHero(h.id, { rarity: h.rarity, stats: h.stats, kit: h.kit, constellations: h.constellations, element: h.element }).accountsStrict({ admin: admin.publicKey, config: PDA.config, hero: PDA.hero(h.id), systemProgram: web3.SystemProgram.programId }).rpc();
  }
  if (await exists(PDA.enemy(e.enemyId))) continue;
  await program.methods.createEnemy(new BN(e.enemyId), h.id, new BN(e.reward * 1_000_000), e.maxRarity)
    .accountsStrict({ admin: admin.publicKey, config: PDA.config, hero: PDA.hero(h.id), enemy: PDA.enemy(e.enemyId), systemProgram: web3.SystemProgram.programId }).rpc();
  log("enemy", e.enemyId);
}

// Cosmetic sinks: [id, MONO price, shard price] (0 = not sold for that currency).
for (const [id, mono, shards] of [[1, 60, 250], [2, 25, 100], [3, 0, 600]]) {
  const key = web3.PublicKey.findProgramAddressSync([Buffer.from("cosmetic"), Buffer.from([id])], PROGRAM_ID)[0];
  if (await exists(key)) continue;
  await program.methods.createCosmetic(id, new BN(mono * 1_000_000), new BN(shards)).accountsStrict({ admin: admin.publicKey, config: PDA.config, cosmetic: key, systemProgram: web3.SystemProgram.programId }).rpc();
  log("cosmetic", id);
}
if (!config.loaners) {
  await program.methods.setLoaners(LOANERS).accountsStrict({ admin: admin.publicKey, config: PDA.config })
    .remainingAccounts(LOANERS.map((id) => ({ pubkey: PDA.hero(id), isWritable: false, isSigner: false }))).rpc();
  log("loaners", LOANERS.join(", "));
}
if (!(await exists(PDA.season(SEASON)))) {
  const now = Math.floor(Date.now() / 1000);
  await program.methods.createSeason(SEASON, new BN(now - 86_400), new BN(now + 56 * 86_400))
    .accountsStrict({ admin: admin.publicKey, config: PDA.config, season: PDA.season(SEASON), leaderboard: PDA.leaderboard(SEASON), systemProgram: web3.SystemProgram.programId }).rpc();
  log("season", SEASON);
}

// Demo players: registered (the three loaners; no MONO grant, since free wallets would farm it), plus
// test USDC, 10 of which buys their first 100 MONO.
const registered = [];
for (const kp of [demo, rival]) {
  if (!(await exists(PDA.player(kp.publicKey)))) {
    await program.methods.register().accountsStrict({ player: kp.publicKey, config: PDA.config, playerRecord: PDA.player(kp.publicKey), monoMint: PDA.monoMint, playerMono: spl.getAssociatedTokenAddressSync(PDA.monoMint, kp.publicKey), tokenProgram: spl.TOKEN_PROGRAM_ID, associatedTokenProgram: spl.ASSOCIATED_TOKEN_PROGRAM_ID, systemProgram: web3.SystemProgram.programId })
      .remainingAccounts([0, 1, 2].map((i) => ({ pubkey: PDA.loaner(kp.publicKey, i), isWritable: true, isSigner: false }))).signers([kp]).rpc();
    registered.push(kp.publicKey.toBase58());
  }
  const ata = (await spl.getOrCreateAssociatedTokenAccount(conn, admin, usdcMint, kp.publicKey)).address;
  if ((await spl.getAccount(conn, ata)).amount > 0n) continue;
  await spl.mintTo(conn, admin, usdcMint, ata, admin, 1_000_000_000);
  await program.methods.buyMono(new BN(100_000_000)).accountsStrict({ player: kp.publicKey, config: PDA.config, playerUsdc: ata, treasury: config.treasury, monoMint: PDA.monoMint, playerMono: spl.getAssociatedTokenAddressSync(PDA.monoMint, kp.publicKey), tokenProgram: spl.TOKEN_PROGRAM_ID }).signers([kp]).rpc();
}
log("registered", registered.length, "players");

// The app's test-USDC faucet signs mints with keys/devnet/usdc-faucet.json, so it must be the USDC mint authority (as on devnet).
const faucet = keypair(path.join(ROOT, "keys/devnet/usdc-faucet.json"));
if ((await spl.getMint(conn, usdcMint)).mintAuthority?.equals(admin.publicKey)) {
  await spl.setAuthority(conn, admin, usdcMint, admin, spl.AuthorityType.MintTokens, faucet.publicKey);
  log("usdc mint authority ->", faucet.publicKey.toBase58());
}

// --duel: leave a live PvP duel (rival's Oskar vs demo's Brannoc) mid-fight, for a chain whose players own fixture heroes.
if (process.argv.includes("--duel")) {
  const charOf = async (owner, heroId) => (await program.account.character.all()).find((c) => c.account.owner.equals(owner.publicKey) && c.account.heroId === heroId);
  const [theirs, mine] = [await charOf(rival, 204), await charOf(demo, 201)];
  const battle = web3.PublicKey.findProgramAddressSync([Buffer.from("battle"), theirs.publicKey.toBuffer()], PROGRAM_ID)[0];
  if (!theirs.account.inBattle && !mine.account.inBattle) {
    const escrow = web3.PublicKey.findProgramAddressSync([Buffer.from("battle_escrow"), battle.toBuffer()], PROGRAM_ID)[0];
    const mono = (k) => spl.getAssociatedTokenAddressSync(PDA.monoMint, k.publicKey);
    const tok = spl.TOKEN_PROGRAM_ID, sys = web3.SystemProgram.programId;
    await program.methods.createChallenge(new BN(10_000_000), null).accountsStrict({ challenger: rival.publicKey, config: PDA.config, character: theirs.publicKey, battle, escrow, monoMint: PDA.monoMint, challengerMono: mono(rival), tokenProgram: tok, systemProgram: sys }).signers([rival]).rpc();
    await program.methods.acceptChallenge().accountsStrict({ accepter: demo.publicKey, config: PDA.config, battle, escrow, challengerChar: theirs.publicKey, challengerHero: PDA.hero(204), character: mine.publicKey, hero: PDA.hero(201), accepterMono: mono(demo), tokenProgram: tok }).signers([demo]).rpc();
    log("duel started");
  }
}
log("demo player", demo.publicKey.toBase58(), "rival", rival.publicKey.toBase58());
writeFileSync(path.join(ROOT, "app/public/demo-player.json"), JSON.stringify({ demo: Array.from(demo.secretKey), rival: Array.from(rival.secretKey) }));
log("done");
