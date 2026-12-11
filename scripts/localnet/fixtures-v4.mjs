// Writes Character account fixtures for a throwaway demo validator (reveal cannot run on a plain local validator,
// so owned heroes are preloaded the way app/e2e/fixtures.mjs preloads v3 characters).
//   node scripts/localnet/fixtures-v4.mjs <out-dir>
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import { BN, KEYS, PDA, PROGRAM_ID, coder, keypair, web3 } from "./v4.mjs";

const out = process.argv[2];
mkdirSync(out, { recursive: true });
const owners = { demo: keypair(path.join(KEYS, "demo-player.json")), rival: keypair(path.join(KEYS, "demo-rival.json")) };
// [owner, hero_id, serial]
const OWNED = [
  ["demo", 101, 1], ["demo", 103, 5], ["demo", 201, 3], ["demo", 201, 17], ["demo", 301, 9], ["demo", 305, 22],
  ["rival", 102, 2], ["rival", 204, 8], ["rival", 302, 14],
];
let i = 0;
for (const [who, heroId, serial] of OWNED) {
  const pull = web3.Keypair.fromSeed(Uint8Array.from({ length: 32 }, (_, k) => (k === 0 ? ++i : 7))).publicKey;
  const [pk, bump] = PDA.character(pull, 0);
  const data = await coder.encode("Character", { owner: owners[who].publicKey, banner: PDA.banner(1), hero_id: heroId, serial, listed: false, in_battle: false, constellation: 0, loaner: false, bump });
  writeFileSync(path.join(out, `${pk.toBase58()}.json`), JSON.stringify({ pubkey: pk.toBase58(), account: { lamports: 5_000_000, data: [data.toString("base64"), "base64"], owner: PROGRAM_ID.toBase58(), executable: false, rentEpoch: 0, space: data.length } }));
}

// Pity and an in-flight pull. Demo has pity progress; rival has a 10-pull waiting on a Switchboard commit that never reveals,
// which is what a real unrevealed pull looks like on this chain.
const SWITCHBOARD = new web3.PublicKey("Aio4gaXjXzJNVLtzwtNVmSqGKpANtXhybbkhtAC94ji2");
const DISC = Buffer.from([10, 66, 229, 135, 220, 239, 217, 114]);
const write = (pk, owner, data) => writeFileSync(path.join(out, `${pk.toBase58()}.json`), JSON.stringify({ pubkey: pk.toBase58(), account: { lamports: 10_000_000, data: [data.toString("base64"), "base64"], owner: owner.toBase58(), executable: false, rentEpoch: 0, space: data.length } }));
const banner = PDA.banner(1);
const pityPda = (w) => web3.PublicKey.findProgramAddressSync([Buffer.from("pity"), banner.toBuffer(), w.toBuffer()], PROGRAM_ID);
const randomness = web3.Keypair.fromSeed(Uint8Array.from({ length: 32 }, () => 99)).publicKey;
const [pullPk, pullBump] = web3.PublicKey.findProgramAddressSync([Buffer.from("pull"), randomness.toBuffer()], PROGRAM_ID);
const [demoPity, demoBump] = pityPda(owners.demo.publicKey);
const [rivalPity, rivalBump] = pityPda(owners.rival.publicKey);
write(demoPity, PROGRAM_ID, await coder.encode("Pity", { track: { since_five: 58, since_four: 6, guaranteed: true }, in_flight: null, bump: demoBump }));
write(rivalPity, PROGRAM_ID, await coder.encode("Pity", { track: { since_five: 12, since_four: 2, guaranteed: false }, in_flight: pullPk, bump: rivalBump }));
write(pullPk, PROGRAM_ID, await coder.encode("Pull", { player: owners.rival.publicKey, banner, randomness, count: 10, pulled_slot: new BN(5), revealed: false, bump: pullBump }));
const sb = Buffer.alloc(408);
DISC.copy(sb); sb.writeBigUInt64LE(4n, 104); // seed_slot
write(randomness, SWITCHBOARD, sb);

console.log(`wrote ${OWNED.length} characters to ${out}`);
