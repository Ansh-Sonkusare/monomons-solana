// Writes Character, Pity and Pull account fixtures for a throwaway demo validator (heroes are
// preloaded so the journey starts with a collection; app/e2e/fixtures.mjs does the same for v3).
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
// Borsh writes an Option's None as one byte, but the program allocates the full declared size and
// `init_if_needed` refuses a shorter account, so every fixture is padded to it.
const encode = async (name, v) => { const d = await coder.encode(name, v); return Buffer.concat([d, Buffer.alloc(coder.size(name) - d.length)]); };
let i = 0;
for (const [who, heroId, serial] of OWNED) {
  const pull = web3.Keypair.fromSeed(Uint8Array.from({ length: 32 }, (_, k) => (k === 0 ? ++i : 7))).publicKey;
  const [pk, bump] = PDA.character(pull, 0);
  const data = await encode("Character", { owner: owners[who].publicKey, banner: PDA.banner(1), hero_id: heroId, serial, listed: false, in_battle: false, constellation: 0, loaner: false, bump, soulbound: false });
  writeFileSync(path.join(out, `${pk.toBase58()}.json`), JSON.stringify({ pubkey: pk.toBase58(), account: { lamports: 5_000_000, data: [data.toString("base64"), "base64"], owner: PROGRAM_ID.toBase58(), executable: false, rentEpoch: 0, space: data.length } }));
}

// Pity and an in-flight pull. Demo has pity progress; rival has a 10-pull whose target slot (7) ages out of
// SlotHashes once the validator passes slot 519, so revealing it forfeits it.
const write = (pk, owner, data) => writeFileSync(path.join(out, `${pk.toBase58()}.json`), JSON.stringify({ pubkey: pk.toBase58(), account: { lamports: 10_000_000, data: [data.toString("base64"), "base64"], owner: owner.toBase58(), executable: false, rentEpoch: 0, space: data.length } }));
const banner = PDA.banner(1);
const pityPda = (w) => web3.PublicKey.findProgramAddressSync([Buffer.from("pity"), banner.toBuffer(), w.toBuffer()], PROGRAM_ID);
const randomness = web3.Keypair.fromSeed(Uint8Array.from({ length: 32 }, () => 99)).publicKey;
const [pullPk, pullBump] = web3.PublicKey.findProgramAddressSync([Buffer.from("pull"), randomness.toBuffer()], PROGRAM_ID);
const [demoPity, demoBump] = pityPda(owners.demo.publicKey);
const [rivalPity, rivalBump] = pityPda(owners.rival.publicKey);
write(demoPity, PROGRAM_ID, await encode("Pity", { track: { since_five: 58, since_four: 6, guaranteed: true }, in_flight: null, bump: demoBump }));
write(rivalPity, PROGRAM_ID, await encode("Pity", { track: { since_five: 12, since_four: 2, guaranteed: false }, in_flight: pullPk, bump: rivalBump }));
write(pullPk, PROGRAM_ID, await encode("Pull", { player: owners.rival.publicKey, banner, randomness, count: 10, pulled_slot: new BN(5), revealed: false, bump: pullBump, target_slot: new BN(13), soulbound: false }));

console.log(`wrote ${OWNED.length} characters to ${out}`);
