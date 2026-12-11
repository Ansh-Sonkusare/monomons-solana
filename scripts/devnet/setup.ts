// One-time devnet setup: test USDC, initialize, the Genesis banner and the four tuned enemies.
// Safe to rerun: each step is skipped when its account already exists.
import { createMint, getOrCreateAssociatedTokenAccount } from "@solana/spl-token";
import { existsSync } from "node:fs";
import * as anchor from "@coral-xyz/anchor";
import BN from "bn.js";
import { PDA, UNIT, admin, ata, connection, loadDeployment, program, programs, saveDeployment, send } from "./lib.ts";

const exists = async (k: anchor.web3.PublicKey) => (await connection.getAccountInfo(k)) !== null;
const bn = (n: bigint | number) => new BN(n.toString());

/** From sim/: each enemy is beaten about half the time by its capped tier, with a 10% vault edge. */
const ENEMIES = [
  { id: 0, name: "Slime", maxTier: 0, stats: { hp: 115, atk: 11, def: 10, spd: 10 }, rewardBps: 10_129 },
  { id: 1, name: "Fox Spirit", maxTier: 1, stats: { hp: 95, atk: 17, def: 12, spd: 12 }, rewardBps: 8_259 },
  { id: 2, name: "Stone Golem", maxTier: 2, stats: { hp: 130, atk: 18, def: 14, spd: 14 }, rewardBps: 7_584 },
  { id: 3, name: "Wyrm", maxTier: 3, stats: { hp: 140, atk: 23, def: 16, spd: 16 }, rewardBps: 7_783 },
];

console.log(`admin ${admin.publicKey.toBase58()} · program ${program.programId.toBase58()}`);

/** Circle's devnet USDC, so players can fund themselves at faucet.circle.com. Other clusters get a fresh test mint. */
const CIRCLE_DEVNET_USDC = "4zMMC9srt5Ri5X14GAgXhaHii3GnPAEERYPJgZJDncDU";
let usdcMint: anchor.web3.PublicKey;
if (existsSync("deployment.json")) {
  usdcMint = new anchor.web3.PublicKey(loadDeployment().usdcMint);
} else if (connection.rpcEndpoint.includes("devnet")) {
  usdcMint = new anchor.web3.PublicKey(process.env.USDC_MINT ?? CIRCLE_DEVNET_USDC);
} else {
  usdcMint = await createMint(connection, admin, admin.publicKey, null, 6);
  console.log(`  test USDC mint: ${usdcMint.toBase58()}`);
}
const treasury = (await getOrCreateAssociatedTokenAccount(connection, admin, usdcMint, admin.publicKey)).address;
saveDeployment({ usdcMint: usdcMint.toBase58(), treasury: treasury.toBase58(), program: program.programId.toBase58() });

if (!(await exists(PDA.config))) {
  const ix = await program.methods
    .initialize(bn(100_000), bn(100n * UNIT), 500, 500, bn(150))
    .accountsStrict({ admin: admin.publicKey, config: PDA.config, monoMint: PDA.monoMint, arenaVault: PDA.arenaVault, adminMono: ata(admin.publicKey, PDA.monoMint), usdcMint, treasury, tokenProgram: programs.tokenProgram, associatedTokenProgram: programs.associatedTokenProgram, systemProgram: programs.systemProgram })
    .instruction();
  await send([ix], [admin], "initialize");
}

if (!(await exists(PDA.banner(1)))) {
  const tiers = [[7_000, 700], [2_000, 200], [800, 80], [200, 20]].map(([oddsBps, supply]) => ({ oddsBps, supply }));
  const ix = await program.methods
    .createBanner(bn(1), bn(10n * UNIT), tiers)
    .accountsStrict({ admin: admin.publicKey, config: PDA.config, banner: PDA.banner(1), systemProgram: programs.systemProgram })
    .instruction();
  await send([ix], [admin], "create_banner 1 (Genesis)");
}

for (const e of ENEMIES) {
  if (await exists(PDA.enemy(e.id))) continue;
  const ix = await program.methods
    .createEnemy(bn(e.id), e.stats, e.rewardBps, bn(UNIT), bn(50n * UNIT), e.maxTier)
    .accountsStrict({ admin: admin.publicKey, config: PDA.config, enemy: PDA.enemy(e.id), systemProgram: programs.systemProgram })
    .instruction();
  await send([ix], [admin], `create_enemy ${e.id} (${e.name})`);
}
console.log("setup done");
