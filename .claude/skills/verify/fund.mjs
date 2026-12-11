// Give both burner players 5 SOL and 1,000 test USDC (admin is the mint authority on a local stack).
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
const [rpc, state] = process.argv.slice(2);
const require = createRequire(new URL("../../../app/package.json", import.meta.url));
const { Connection, Keypair, PublicKey, LAMPORTS_PER_SOL } = require("@solana/web3.js");
const { getOrCreateAssociatedTokenAccount, mintTo } = require("@solana/spl-token");
const c = new Connection(rpc, "confirmed");
const admin = Keypair.fromSecretKey(Uint8Array.from(JSON.parse(readFileSync(`${state}/admin.json`))));
const mint = new PublicKey(JSON.parse(readFileSync(`${state}/deployment.json`)).usdcMint);
const w = JSON.parse(readFileSync(`${state}/wallets.json`));
for (const who of [w.a, w.b]) {
  const pk = new PublicKey(who);
  await c.confirmTransaction(await c.requestAirdrop(pk, 5 * LAMPORTS_PER_SOL), "confirmed");
  const ata = await getOrCreateAssociatedTokenAccount(c, admin, mint, pk);
  await mintTo(c, admin, mint, ata.address, admin, 1_000_000_000n);
}
console.log("funded", w.a, w.b);
