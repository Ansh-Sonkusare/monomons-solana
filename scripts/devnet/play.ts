// End-to-end devnet match: two players register, buy MONO, pull with real Switchboard randomness,
// reveal, then play one PvP duel and one PvE fight to the finish.
import * as anchor from "@coral-xyz/anchor";
import BN from "bn.js";
import { Keypair, PublicKey, SystemProgram } from "@solana/web3.js";
import { getOrCreateAssociatedTokenAccount, mintTo } from "@solana/spl-token";
import {
  PDA, UNIT, admin, ata, commitWith, connection, loadDeployment, localKeypair, program, programs, revealWith, send, switchboard,
} from "./lib.ts";

const bn = (n: bigint | number) => new BN(n.toString());
const TIERS = ["Common", "Rare", "Epic", "Legendary"];
const { usdcMint: usdcStr, treasury: treasuryStr } = loadDeployment();
const usdcMint = new PublicKey(usdcStr), treasury = new PublicKey(treasuryStr);
let sbx: Awaited<ReturnType<typeof switchboard>>;
const mono = (w: PublicKey) => ata(w, PDA.monoMint);
const monoBalance = async (w: PublicKey) => Number((await connection.getTokenAccountBalance(mono(w))).value.uiAmount);

async function prepare(p: Keypair, label: string) {
  console.log(`\n${label} ${p.publicKey.toBase58()}`);
  if ((await connection.getBalance(p.publicKey)) < 200_000_000 && !p.publicKey.equals(admin.publicKey)) {
    await send([SystemProgram.transfer({ fromPubkey: admin.publicKey, toPubkey: p.publicKey, lamports: 300_000_000 })], [admin], "fund 0.3 SOL");
  }
  if (!(await connection.getAccountInfo(PDA.player(p.publicKey)))) {
    const ix = await program.methods.register()
      .accountsStrict({ player: p.publicKey, config: PDA.config, playerRecord: PDA.player(p.publicKey), monoMint: PDA.monoMint, playerMono: mono(p.publicKey), ...programs })
      .instruction();
    await send([ix], [p], "register (+100 MONO)");
  }
  let usdc: Awaited<ReturnType<typeof getOrCreateAssociatedTokenAccount>>;
  try {
    usdc = await getOrCreateAssociatedTokenAccount(connection, admin, usdcMint, p.publicKey);
    await mintTo(connection, admin, usdcMint, usdc.address, admin, 20n * UNIT);
  } catch {
    console.log("  admin cannot mint this USDC (Circle devnet USDC?): skipping buy_mono, the starter grant covers the match");
    return;
  }
  const buy = await program.methods.buyMono(bn(50n * UNIT))
    .accountsStrict({ player: p.publicKey, config: PDA.config, playerUsdc: usdc.address, treasury, monoMint: PDA.monoMint, playerMono: mono(p.publicKey), tokenProgram: programs.tokenProgram })
    .instruction();
  await send([buy], [p], "buy_mono 50 for 5 USDC");
}

async function pullAndReveal(p: Keypair): Promise<PublicKey> {
  const { randomness, key } = await commitWith(sbx, (rnd) => program.methods.pull()
    .accountsStrict({ player: p.publicKey, banner: PDA.banner(1), pull: PDA.pull(rnd), randomnessAccount: rnd, monoMint: PDA.monoMint, playerMono: mono(p.publicKey), tokenProgram: programs.tokenProgram, systemProgram: programs.systemProgram })
    .instruction(), [p], "pull (burns 10 MONO)");
  const pull = PDA.pull(key), character = PDA.character(pull);
  const reveal = await program.methods.reveal()
    .accountsStrict({ revealer: admin.publicKey, puller: p.publicKey, banner: PDA.banner(1), pull, randomnessAccount: key, character, systemProgram: programs.systemProgram })
    .instruction();
  await revealWith(randomness, reveal, [], "reveal (signed by admin, character goes to the puller)");
  const c: any = await (program.account as any).character.fetch(character);
  console.log(`  → ${TIERS[c.tier]} ${character.toBase58()} · HP ${c.stats.hp} ATK ${c.stats.atk} DEF ${c.stats.def} SPD ${c.stats.spd}`);
  return character;
}

async function pvp(a: Keypair, ca: PublicKey, b: Keypair, cb: PublicKey) {
  console.log("\nPvP duel, 10 MONO each");
  const battle = PDA.battle(ca), escrow = PDA.escrow(battle);
  const create = await program.methods.createChallenge(bn(10n * UNIT), null)
    .accountsStrict({ challenger: a.publicKey, config: PDA.config, character: ca, battle, escrow, monoMint: PDA.monoMint, challengerMono: mono(a.publicKey), ...{ tokenProgram: programs.tokenProgram, systemProgram: programs.systemProgram } })
    .instruction();
  await send([create], [a], "create_challenge");
  const accept = await program.methods.acceptChallenge()
    .accountsStrict({ accepter: b.publicKey, config: PDA.config, battle, escrow, challengerChar: ca, character: cb, accepterMono: mono(b.publicKey), tokenProgram: programs.tokenProgram })
    .instruction();
  await send([accept], [b], "accept_challenge");
  const before = [await monoBalance(a.publicKey), await monoBalance(b.publicKey)];
  for (;;) {
    const bt: any = await (program.account as any).battle.fetchNullable(battle);
    if (!bt) break;
    const side = bt.toMove as number;
    const mover = side === 0 ? a : b;
    const mv = bt.specialUsed[side] ? 0 : 1;
    const ix = await program.methods.takeTurn(mv)
      .accountsStrict({ player: mover.publicKey, config: PDA.config, battle, escrow, arenaVault: PDA.arenaVault, challengerChar: ca, opponentChar: cb, challengerMono: mono(a.publicKey), opponentMono: mono(b.publicKey), challenger: a.publicKey, tokenProgram: programs.tokenProgram })
      .instruction();
    await send([ix], [mover], `turn ${bt.turn}: ${side === 0 ? "A" : "B"} ${mv ? "Special" : "Attack"} · HP ${bt.hp[0]} vs ${bt.hp[1]}`);
  }
  const after = [await monoBalance(a.publicKey), await monoBalance(b.publicKey)];
  console.log(`  settled: A ${before[0]} → ${after[0]} MONO, B ${before[1]} → ${after[1]} MONO`);
}

async function pve(p: Keypair, c: PublicKey) {
  const tier = ((await (program.account as any).character.fetch(c)) as any).tier as number;
  console.log(`\nPvE vs enemy ${tier}, 5 MONO`);
  const battle = PDA.battle(c), escrow = PDA.escrow(battle);
  const start = await program.methods.startPve(bn(5n * UNIT))
    .accountsStrict({ player: p.publicKey, config: PDA.config, character: c, enemy: PDA.enemy(tier), battle, escrow, monoMint: PDA.monoMint, playerMono: mono(p.publicKey), tokenProgram: programs.tokenProgram, systemProgram: programs.systemProgram })
    .instruction();
  await send([start], [p], "start_pve");
  const before = await monoBalance(p.publicKey);
  for (let round = 1; ; round++) {
    const bt: any = await (program.account as any).battle.fetchNullable(battle);
    if (!bt) break;
    const mv = bt.specialUsed[0] ? 0 : 1;
    const { randomness, key } = await commitWith(sbx, (rnd) => program.methods.commitPveTurn(mv)
      .accountsStrict({ player: p.publicKey, config: PDA.config, battle, randomnessAccount: rnd })
      .instruction(), [p], `round ${round}: commit ${mv ? "Special" : "Attack"} · HP ${bt.hp[0]} vs ${bt.hp[1]}`);
    const resolve = await program.methods.resolvePveTurn()
      .accountsStrict({ resolver: admin.publicKey, config: PDA.config, battle, randomnessAccount: key, escrow, arenaVault: PDA.arenaVault, character: c, enemy: PDA.enemy(tier), playerMono: mono(p.publicKey), challenger: p.publicKey, tokenProgram: programs.tokenProgram })
      .instruction();
    await revealWith(randomness, resolve, [], `round ${round}: resolve (enemy move from VRF)`);
  }
  console.log(`  settled: ${before} → ${await monoBalance(p.publicKey)} MONO`);
}

const a = localKeypair("player-a"), b = localKeypair("player-b");
await prepare(a, "Player A");
await prepare(b, "Player B");
if (process.env.STOP_AFTER === "prepare") process.exit(0);
sbx = await switchboard();
console.log("\nPulls");
const ca = await pullAndReveal(a);
const cb = await pullAndReveal(b);
await pvp(a, ca, b, cb);
await pve(a, ca);
console.log("\ndone");
