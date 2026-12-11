import { createRequire } from "node:module";
import { writeFileSync, mkdirSync } from "node:fs";
const require = createRequire(new URL("../package.json", import.meta.url));
const anchor = require("@coral-xyz/anchor");
const { Keypair, PublicKey } = require("@solana/web3.js");
const idl = require("../idl/monomons.json");
const coder = new anchor.BorshAccountsCoder(idl);
const owner = new PublicKey(idl.address);
mkdirSync("accounts", { recursive: true });
const A = Keypair.generate(), B = Keypair.generate();
const chars = [
  [A, 0, { hp: 115, atk: 12, def: 11, spd: 12 }],
  [A, 2, { hp: 130, atk: 19, def: 15, spd: 15 }],
  [B, 0, { hp: 100, atk: 11, def: 10, spd: 10 }],
  [A, 1, { hp: 105, atk: 15, def: 12, spd: 13 }],
  [A, 3, { hp: 140, atk: 22, def: 17, spd: 18 }],
];
const out = { A: Array.from(A.secretKey), B: Array.from(B.secretKey), a: A.publicKey.toBase58(), b: B.publicKey.toBase58(), chars: [] };
for (const [kp, tier, stats] of chars) {
  const pk = Keypair.generate().publicKey;
  const data = await coder.encode("Character", { owner: kp.publicKey, banner: PublicKey.default, tier, listed: false, stats, inBattle: false, bump: 255 });
  writeFileSync(`accounts/${pk.toBase58()}.json`, JSON.stringify({ pubkey: pk.toBase58(), account: { lamports: 10_000_000, data: [data.toString("base64"), "base64"], owner: owner.toBase58(), executable: false, rentEpoch: 0, space: data.length } }));
  out.chars.push(pk.toBase58());
}
writeFileSync("wallets.json", JSON.stringify(out));
console.log(out.a, out.b, out.chars);
