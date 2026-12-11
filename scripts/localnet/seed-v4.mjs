// Seeds a local validator with the v4 program, heroes and banner 1, and a registered demo player.
//   node scripts/localnet/seed-v4.mjs [rpc]      (default http://127.0.0.1:8899)
// Idempotent: every step checks the chain first.
import { execFileSync } from "node:child_process";
import path from "node:path";
import { writeFileSync } from "node:fs";
import { ROOT, KEYS, PDA, ROSTER, SUPPLY, FEATURED, LOANERS, SEASON, idl, anchor, web3, spl, BN, keypair } from "./v4.mjs";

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
  await program.methods.initialize(new BN(100_000), new BN(100_000_000), 500, 500, new BN(150))
    .accountsStrict({ admin: admin.publicKey, config: PDA.config, monoMint: PDA.monoMint, arenaVault: PDA.arenaVault, usdcMint, treasury, tokenProgram: spl.TOKEN_PROGRAM_ID, systemProgram: web3.SystemProgram.programId }).rpc();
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
    slots: ROSTER.map((h) => ({ heroId: h.id, supply: SUPPLY[h.id] })),
  };
  await program.methods.createBanner(new BN(1), input).accountsStrict({ admin: admin.publicKey, config: PDA.config, banner: PDA.banner(1), systemProgram: web3.SystemProgram.programId })
    .remainingAccounts(ROSTER.map((h) => ({ pubkey: PDA.hero(h.id), isWritable: true, isSigner: false }))).rpc();
  log("banner 1");
}

// A local validator keeps the SlotHashes sysvar, and there is no Switchboard oracle here.
if (!("slotHashes" in config.randomnessSource)) {
  await program.methods.setRandomnessSource({ slotHashes: {} }).accountsStrict({ admin: admin.publicKey, config: PDA.config, systemProgram: web3.SystemProgram.programId }).rpc();
  log("randomness source: SlotHashes");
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

// Demo players: registered (100 MONO starter grant and the three loaners), plus test USDC to buy more MONO.
const registered = [];
for (const kp of [demo, rival]) {
  if (!(await exists(PDA.player(kp.publicKey)))) {
    await program.methods.register().accountsStrict({ player: kp.publicKey, config: PDA.config, playerRecord: PDA.player(kp.publicKey), monoMint: PDA.monoMint, playerMono: spl.getAssociatedTokenAddressSync(PDA.monoMint, kp.publicKey), tokenProgram: spl.TOKEN_PROGRAM_ID, associatedTokenProgram: spl.ASSOCIATED_TOKEN_PROGRAM_ID, systemProgram: web3.SystemProgram.programId })
      .remainingAccounts([0, 1, 2].map((i) => ({ pubkey: PDA.loaner(kp.publicKey, i), isWritable: true, isSigner: false }))).signers([kp]).rpc();
    registered.push(kp.publicKey.toBase58());
  }
  const ata = (await spl.getOrCreateAssociatedTokenAccount(conn, admin, usdcMint, kp.publicKey)).address;
  if ((await spl.getAccount(conn, ata)).amount === 0n) await spl.mintTo(conn, admin, usdcMint, ata, admin, 1_000_000_000);
}
log("registered", registered.length, "players");
log("demo player", demo.publicKey.toBase58(), "rival", rival.publicKey.toBase58());
writeFileSync(path.join(ROOT, "app/public/demo-player.json"), JSON.stringify({ demo: Array.from(demo.secretKey), rival: Array.from(rival.secretKey) }));
log("done");
