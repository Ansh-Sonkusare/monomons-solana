// Wallet connection: Wallet Standard discovery through wallet-adapter-react, the burner and demo players, and the header, modal and banners built on them.
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { WalletReadyState, type Adapter, type WalletName } from "@solana/wallet-adapter-base";
import { WalletProvider, useWallet } from "@solana/wallet-adapter-react";
import type { PublicKey, Transaction } from "@solana/web3.js";
import { CLUSTER, RPC, explorerAddress, burnerWallet, connection, demoWallet, describeError, short, type Wallet } from "./chain";
import { FAUCET_USDC, airdrop, faucetUsdc } from "./actions";
import { useApp } from "./App";
import { TitleTag, useEquipped } from "./cosmetics";

const STORE = "monomons-wallet";
const NO_ADAPTERS: Adapter[] = [];
const autoConnect = async () => localStorage.getItem(STORE) === "adapter";

/** Mounts Wallet Standard discovery. Wallets that register later (an extension that loads after the page) still appear. */
export const WalletRoot = ({ children }: { children: ReactNode }) => (
  <WalletProvider wallets={NO_ADAPTERS} autoConnect={autoConnect} localStorageKey="monomons-adapter" onError={() => {}}>{children}</WalletProvider>
);

const standardChains = (a: Adapter): readonly string[] | undefined => {
  const std: unknown = "wallet" in a ? a.wallet : undefined;
  const chains = typeof std === "object" && std !== null && "chains" in std ? std.chains : undefined;
  return Array.isArray(chains) ? chains.filter((c): c is string => typeof c === "string") : undefined;
};

export type Session = ReturnType<typeof useSession>;

/** The one wallet the app signs with, however it was connected, plus the actions that change it. */
export function useSession(onError: (message: string) => void) {
  const ad = useWallet();
  const [local, setLocal] = useState<Wallet | null>(() => (localStorage.getItem(STORE) === "burner" ? burnerWallet() : null));
  const [wanted, setWanted] = useState<WalletName | null>(null);
  const [modal, setModal] = useState(false);

  useEffect(() => {
    const saved = localStorage.getItem(STORE);
    if (saved === "demo" || saved === "rival") demoWallet(saved).then(setLocal).catch(() => localStorage.removeItem(STORE));
  }, []);

  const { connected, connecting, publicKey, wallet, signTransaction, signAllTransactions, select, connect, disconnect } = ad;
  useEffect(() => {
    if (!wanted || wallet?.adapter.name !== wanted || connected || connecting) return;
    setWanted(null);
    connect().catch((e) => { localStorage.removeItem(STORE); onError(describeError(e)); });
  }, [wanted, wallet, connected, connecting, connect, onError]);

  const adapterWallet = useMemo<Wallet | null>(() => {
    if (!connected || !publicKey || !signTransaction || !wallet) return null;
    return {
      kind: "adapter", name: wallet.adapter.name, icon: wallet.adapter.icon, publicKey, chains: standardChains(wallet.adapter), signTransaction,
      signAllTransactions: signAllTransactions ?? (async (txs) => { const out: Transaction[] = []; for (const tx of txs) out.push(await signTransaction(tx)); return out; }),
    };
  }, [connected, publicKey, wallet, signTransaction, signAllTransactions]);

  const dropAdapter = useCallback(async () => { select(null); if (connected) await disconnect().catch(() => {}); }, [select, connected, disconnect]);

  return {
    w: local ?? adapterWallet,
    connecting: connecting || wanted !== null,
    wallets: ad.wallets,
    modal, setModal,
    connectStandard(name: WalletName) { setLocal(null); localStorage.setItem(STORE, "adapter"); setWanted(name); select(name); setModal(false); },
    async connectLocal(kind: "burner" | "demo" | "rival") {
      try {
        const next = kind === "burner" ? burnerWallet() : await demoWallet(kind);
        await dropAdapter();
        localStorage.setItem(STORE, kind);
        setLocal(next); setModal(false);
      } catch (e) { onError(describeError(e)); }
    },
    async disconnect() { localStorage.removeItem(STORE); setLocal(null); setModal(false); await dropAdapter(); },
  };
}

// ---------- network ----------
const GENESIS: Record<string, string> = { EtWTRABZaYq6iMfeYKouRu166VU2xqa1wcaWoxPkrZBG: "devnet", "5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d": "mainnet-beta", "4uhcVJyU9pJkvQyS88uRDiswHXSCkY3zQawwpjk2NsNY": "testnet" };

/** Which cluster the RPC really is, by genesis hash. Null until known or when the RPC is down. */
export function useCluster(): string | null {
  const [cluster, setCluster] = useState<string | null>(null);
  useEffect(() => { connection.getGenesisHash().then((h) => setCluster(GENESIS[h] ?? "custom"), () => setCluster(null)); }, []);
  return cluster;
}

const LOW_SOL = 0.05;
const host = (() => { try { return new URL(RPC).host; } catch { return RPC; } })();

export function Banners() {
  const { w, snap, busy, run } = useApp();
  const cluster = useCluster();
  const local = /127\.0\.0\.1|localhost/.test(RPC);
  const notes: ReactNode[] = [];
  if (cluster && cluster !== "devnet") {
    notes.push(local
      ? <><b>Local test chain.</b> This app is pointed at <span className="num">{host}</span>, not Solana devnet. Real wallets must be set to the same network.</>
      : <><b>Wrong network.</b> This app expects Solana devnet, but <span className="num">{host}</span> is {cluster === "custom" ? "an unknown chain" : cluster}. Transactions will not work here.</>);
  }
  if (w?.kind === "adapter" && w.chains && !w.chains.includes("solana:devnet")) {
    notes.push(<><b>{w.name} does not list Solana devnet.</b> Switch the wallet to a test network (in its settings, enable testnet mode) or connect another wallet.</>);
  }
  const low = w && snap && snap.sol < LOW_SOL;
  if (low) {
    notes.push(<>
      <b>Low SOL ({snap.sol.toFixed(3)}).</b> Fees and account rent need devnet SOL. Get some at <a href="https://faucet.solana.com" target="_blank" rel="noreferrer">faucet.solana.com</a>.{" "}
      {w.kind !== "adapter" && <button className="wl-mini" disabled={busy} onClick={() => run("Airdrop 1 SOL", () => airdrop(w))}>Airdrop 1 SOL</button>}
    </>);
  }
  if (!notes.length) return null;
  return <div className="wl-banners" role="region" aria-label="Network">{notes.map((n, i) => <div key={i} className={`wl-banner${i === 0 && cluster && cluster !== "devnet" && !local ? " bad" : ""}`}>{n}</div>)}</div>;
}

// ---------- avatar ----------
/** A 5x5 mirrored pixel sigil, unique per address. */
export function Sigil({ address, size = 28 }: { address: string; size?: number }) {
  let h = 2166136261;
  for (const c of address) h = Math.imul(h ^ c.charCodeAt(0), 16777619) >>> 0;
  const hue = 25 + (h % 40);
  const cells: [number, number][] = [];
  for (let y = 0; y < 5; y++) for (let x = 0; x < 3; x++) if ((h >>> (y * 3 + x)) & 1) { cells.push([x, y]); if (x < 2) cells.push([4 - x, y]); }
  return (
    <svg className="wl-sigil" width={size} height={size} viewBox="0 0 5 5" shapeRendering="crispEdges" aria-hidden="true">
      <rect width="5" height="5" fill="#0a0807" />
      {cells.map(([x, y]) => <rect key={`${x}${y}`} x={x} y={y} width="1" height="1" fill={`hsl(${hue} 65% ${55 + ((x + y) % 3) * 8}%)`} />)}
    </svg>
  );
}

// ---------- header ----------
export function AccountMenu({ w, session }: { w: Wallet; session: Session }) {
  const { snap } = useApp();
  const name = snap?.names.get(w.publicKey.toBase58());
  const { title } = useEquipped();
  const [open, setOpen] = useState(false);
  const [copied, setCopied] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const away = (e: MouseEvent) => { if (!box.current?.contains(e.target as Node)) setOpen(false); };
    const esc = (e: KeyboardEvent) => { if (e.key === "Escape") setOpen(false); };
    addEventListener("mousedown", away); addEventListener("keydown", esc);
    return () => { removeEventListener("mousedown", away); removeEventListener("keydown", esc); };
  }, [open]);
  const address = w.publicKey.toBase58();
  const copy = async () => { await navigator.clipboard.writeText(address); setCopied(true); setTimeout(() => setCopied(false), 1500); };
  return (
    <div className="wl-menu" ref={box}>
      <button className="wl-chip" aria-haspopup="menu" aria-expanded={open} onClick={() => setOpen(!open)}>
        <Sigil address={address} />
        <span className="wl-who">{name ? <span>{name}<TitleTag def={title} /></span> : <span className="num">{short(w.publicKey)}</span>}<span className="dim">{name ? `${short(w.publicKey)} · ${w.name}` : w.name}</span></span>
        <span className="dim" aria-hidden="true">▾</span>
      </button>
      {open && (
        <div className="wl-drop" role="menu">
          <div className="wl-drop-head"><WalletIcon w={w} /><div><div className="num wl-addr">{address}</div><div className="dim">{w.name} on {CLUSTER.startsWith("custom") ? "a custom RPC" : CLUSTER}</div></div></div>
          <button role="menuitem" onClick={copy}>{copied ? "Copied" : "Copy address"}</button>
          <a role="menuitem" href={`#Verify/${address}`} onClick={() => setOpen(false)}>Verify my wallet</a>
          <a role="menuitem" href={explorerAddress(w.publicKey)} target="_blank" rel="noreferrer">View on Explorer</a>
          <button role="menuitem" onClick={() => { setOpen(false); session.setModal(true); }}>Switch wallet</button>
          <button role="menuitem" className="danger" onClick={() => { setOpen(false); session.disconnect(); }}>Disconnect</button>
        </div>
      )}
    </div>
  );
}

const WalletIcon = ({ w }: { w: Wallet }) => (w.icon ? <img className="wl-icon" src={w.icon} alt="" width={28} height={28} /> : <Sigil address={w.publicKey.toBase58()} />);

// ---------- modal ----------
const SUGGESTED = [
  { name: "Phantom", url: "https://phantom.app/download" },
  { name: "Solflare", url: "https://solflare.com/download" },
  { name: "Backpack", url: "https://backpack.app/downloads" },
] as const;

export function ConnectModal({ session }: { session: Session }) {
  const local = /127\.0\.0\.1|localhost/.test(RPC);
  const found = session.wallets.filter((x) => x.readyState === WalletReadyState.Installed || x.readyState === WalletReadyState.Loadable);
  const missing = SUGGESTED.filter((s) => !found.some((x) => x.adapter.name.toLowerCase().includes(s.name.toLowerCase())));
  const first = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    first.current?.focus();
    const esc = (e: KeyboardEvent) => { if (e.key === "Escape") session.setModal(false); };
    addEventListener("keydown", esc);
    return () => removeEventListener("keydown", esc);
  }, [session]);
  return (
    <div className="wl-backdrop" onMouseDown={(e) => { if (e.target === e.currentTarget) session.setModal(false); }}>
      <div className="wl-modal gx-panel" role="dialog" aria-modal="true" aria-labelledby="wl-title">
        <div className="wl-title-row">
          <h2 id="wl-title">Connect a wallet</h2>
          <button className="wl-x" aria-label="Close" onClick={() => session.setModal(false)}>×</button>
        </div>
        <div className="wl-sub">Monomons runs on Solana devnet. Use a wallet set to devnet; nothing here costs real money.</div>

        <div className="wl-group">Detected wallets</div>
        {found.length === 0 && <div className="wl-empty">No wallet extension found in this browser.</div>}
        {found.map((x, i) => (
          <button key={x.adapter.name} ref={i === 0 ? first : undefined} className="wl-row" onClick={() => session.connectStandard(x.adapter.name)}>
            <img className="wl-icon" src={x.adapter.icon} alt="" width={32} height={32} />
            <span className="wl-name">{x.adapter.name}</span>
            <span className="wl-tag up">Detected</span>
          </button>
        ))}
        {missing.map((s) => (
          <a key={s.name} className="wl-row off" href={s.url} target="_blank" rel="noreferrer">
            <span className="wl-icon wl-blank" aria-hidden="true">{s.name[0]}</span>
            <span className="wl-name">{s.name}</span>
            <span className="wl-tag">Not installed. Get it</span>
          </a>
        ))}

        <div className="wl-group">No wallet?</div>
        <button ref={found.length ? undefined : first} className="wl-row burner" onClick={() => session.connectLocal("burner")}>
          <span className="wl-icon wl-blank" aria-hidden="true">⚡</span>
          <span className="wl-name">Play instantly (burner)</span>
          <span className="wl-tag">Test networks only</span>
        </button>
        <div className="wl-note">A burner is a throwaway key kept in this browser. Never send real funds to it, and clearing site data loses it.</div>

        {local && <>
          <div className="wl-group">Local test chain</div>
          <div className="row">
            <button className="gx-btn ghost sm" onClick={() => session.connectLocal("demo")}>Demo player</button>
            <button className="gx-btn ghost sm" title="The seeded opponent, for duels" onClick={() => session.connectLocal("rival")}>Rival</button>
          </div>
        </>}
      </div>
    </div>
  );
}

// ---------- test USDC faucet ----------
const FAUCET_KEY = "monomons-faucet";
const FAUCET_WAIT_MS = 60_000;
const LOCAL = /127\.0\.0\.1|localhost/.test(RPC);

/** "Get 50 test USDC", only on devnet or a local chain, one click a minute. */
export function FaucetButton() {
  const { w, snap, busy, run } = useApp();
  const cluster = useCluster();
  const [now, setNow] = useState(Date.now());
  useEffect(() => { const t = setInterval(() => setNow(Date.now()), 1_000); return () => clearInterval(t); }, []);
  if (!w || !snap?.config || !(LOCAL || cluster === "devnet")) return null;
  const wait = Math.ceil((Number(localStorage.getItem(FAUCET_KEY) ?? 0) + FAUCET_WAIT_MS - now) / 1_000);
  return (
    <button className="btn2" disabled={busy || wait > 0} title="Test USDC has no value. It only buys MONO here."
      onClick={() => { localStorage.setItem(FAUCET_KEY, String(Date.now())); setNow(Date.now()); run(`Get ${FAUCET_USDC} test USDC`, () => faucetUsdc(w, snap)); }}>
      {wait > 0 ? `Test USDC again in ${wait}s` : `Get ${FAUCET_USDC} test USDC`}
    </button>
  );
}
