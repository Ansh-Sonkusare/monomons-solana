// Writes Character account fixtures for a throwaway demo validator (reveal cannot run on a plain local validator,
// so owned heroes are preloaded the way app/e2e/fixtures.mjs preloads v3 characters).
//   node scripts/localnet/fixtures-v4.mjs <out-dir>
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import { KEYS, PDA, PROGRAM_ID, coder, keypair, web3 } from "./v4.mjs";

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
console.log(`wrote ${OWNED.length} characters to ${out}`);
