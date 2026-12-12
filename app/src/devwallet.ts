// Dev-only Wallet Standard test wallet (stripped from production builds), so the connect and signing paths run without an extension.
// Enable with ?devwallet=demo|rival|new. Optional: &devchains=mainnet lists only mainnet, &devreject=1 rejects every signature.
import { getWallets } from "@wallet-standard/app";
import { Keypair, Transaction } from "@solana/web3.js";
import { demoPlayerKeypair } from "./chain";

const ICON = "data:image/svg+xml;base64," + btoa('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect width="32" height="32" fill="#1a1410"/><path d="M16 4l10 6v12l-10 6-10-6V10z" fill="none" stroke="#c9a23a" stroke-width="2"/><circle cx="16" cy="16" r="4" fill="#6ef0d2"/></svg>');

export async function registerDevWallet(): Promise<void> {
  const q = new URLSearchParams(location.search);
  const who = q.get("devwallet");
  if (!who) return;
  const kp = who === "demo" || who === "rival" ? await demoPlayerKeypair(who) : Keypair.generate();
  const chains = q.get("devchains") === "mainnet" ? ["solana:mainnet"] as const : ["solana:mainnet", "solana:devnet", "solana:testnet", "solana:localnet"] as const;
  const reject = q.get("devreject") === "1";
  const features = ["solana:signTransaction"] as const;
  const account = { address: kp.publicKey.toBase58(), publicKey: kp.publicKey.toBytes(), chains, features };
  const sign = async (...inputs: { transaction: Uint8Array }[]) => {
    if (reject) throw new Error("User rejected the request.");
    return inputs.map(({ transaction }) => {
      const tx = Transaction.from(transaction);
      tx.partialSign(kp);
      return { signedTransaction: new Uint8Array(tx.serialize({ requireAllSignatures: false })) };
    });
  };
  const listeners = new Set<(p: object) => void>();
  let connected = false;
  getWallets().register({
    version: "1.0.0", name: "Dev Test Wallet", icon: ICON as `data:image/svg+xml;base64,${string}`, chains,
    get accounts() { return connected ? [account] : []; },
    features: {
      "standard:connect": { version: "1.0.0", connect: async () => { connected = true; return { accounts: [account] }; } },
      "standard:disconnect": { version: "1.0.0", disconnect: async () => { connected = false; } },
      "standard:events": { version: "1.0.0", on: (_e: string, l: (p: object) => void) => { listeners.add(l); return () => listeners.delete(l); } },
      "solana:signTransaction": { version: "1.0.0", supportedTransactionVersions: ["legacy"], signTransaction: sign },
    },
  });
}
