import { createContext, useCallback, useContext, useEffect, useRef, useState } from "react";
import { RPC, burnerWallet, connectPhantom, demoWallet, describeError, explorer, short, type Wallet } from "./chain";
import { load, type Snapshot } from "./v4";
import { autoReveal, sideOf, stored } from "./arena3";
import { MonoIcon, Sprite } from "./ui";
import SummonScreen from "./screens/Summon";
import CollectionScreen from "./screens/Collection";
import ArenaScreen from "./screens/Arena";
import MatchScreen from "./screens/Match";
import RankedScreen from "./screens/Ranked";
import WalletScreen from "./screens/Wallet";
import OnboardingLayer from "./onboarding/Onboarding";

type Status = { text: string; sig?: string; error?: boolean } | null;
type Ctx = {
  w: Wallet | null; snap: Snapshot | null; busy: boolean;
  /** Runs one user action: shows its progress, reports a transaction link or a readable error, then reloads chain state. */
  run: <T>(label: string, fn: (stage: (s: string) => void) => Promise<T>) => Promise<T | undefined>;
};
const AppCtx = createContext<Ctx>(null!);
export const useApp = () => useContext(AppCtx);

const LOCAL = /127\.0\.0\.1|localhost/.test(RPC);
const CHAINS = [["http://127.0.0.1:8899", "live :8899"], ["http://127.0.0.1:8901", "demo :8901"]] as const;

const SCREENS = { Summon: SummonScreen, Collection: CollectionScreen, Arena: ArenaScreen, Match: MatchScreen, Ranked: RankedScreen, Wallet: WalletScreen } as const;
type Tab = keyof typeof SCREENS;

export default function App() {
  const fromHash = (): Tab => ((location.hash.slice(1) as Tab) in SCREENS ? (location.hash.slice(1) as Tab) : "Summon");
  const [tab, setTab] = useState<Tab>(fromHash);
  const [w, setW] = useState<Wallet | null>(() => (localStorage.getItem("monomons-wallet") === "burner" ? burnerWallet() : null));
  const [snap, setSnap] = useState<Snapshot | null>(null);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<Status>(null);

  const refresh = useCallback(async () => {
    try { setSnap(await load(w?.publicKey ?? null)); } catch (e) { setStatus({ text: `Could not load chain state: ${describeError(e)}`, error: true }); }
  }, [w]);
  const inMatch = !!w && !!snap?.matches.some((a) => sideOf(a, w.publicKey) >= 0 && a.phase !== "open");
  useEffect(() => { refresh(); const t = setInterval(refresh, inMatch ? 1_500 : 6_000); return () => clearInterval(t); }, [refresh, inMatch]);
  useEffect(() => { location.hash = tab; }, [tab]);
  useEffect(() => { const on = () => setTab(fromHash()); addEventListener("hashchange", on); return () => removeEventListener("hashchange", on); }, []);

  const run: Ctx["run"] = async (label, fn) => {
    setBusy(true);
    setStatus({ text: `${label}…` });
    try {
      const out = await fn((s) => setStatus({ text: `${label}: ${s}…` }));
      setStatus({ text: `${label}: done`, sig: typeof out === "string" && out.length > 60 ? out : undefined });
      return out;
    } catch (e) {
      console.error(e);
      setStatus({ text: `${label} failed. ${describeError(e)}`, error: true });
      return undefined;
    } finally {
      setBusy(false);
      refresh();
    }
  };

  // A Lock in commits; once both sides have, the reveal is sent here so the player never sees a second step.
  const revealing = useRef(new Set<string>());
  useEffect(() => {
    if (!w || !snap) return;
    for (const a of snap.matches) {
      const found = sideOf(a, w.publicKey);
      if (found < 0) continue;
      const side = found as 0 | 1;
      const need = (a.phase === "pickReveal" && !a.picked[side]) || (a.phase === "turnReveal" && !a.revealed[side]);
      const key = `${a.pk.toBase58()}:${a.round}:${a.phase}`;
      if (!need || !stored(a) || revealing.current.has(key)) continue;
      revealing.current.add(key);
      run("Reveal", () => autoReveal(w, a)).then((ok) => { if (ok === undefined) setTimeout(() => revealing.current.delete(key), 4_000); });
    }
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [snap, w]);

  useEffect(() => {
    const saved = localStorage.getItem("monomons-wallet");
    if (saved === "demo" || saved === "rival") demoWallet(saved).then(setW).catch(() => localStorage.removeItem("monomons-wallet"));
  }, []);

  const connect = async (kind: "phantom" | "burner" | "demo" | "rival") => {
    try {
      const next = kind === "burner" ? burnerWallet() : kind === "phantom" ? await connectPhantom() : await demoWallet(kind);
      localStorage.setItem("monomons-wallet", kind);
      setW(next);
    } catch (e) { setStatus({ text: describeError(e), error: true }); }
  };

  const Screen = SCREENS[tab];
  return (
    <AppCtx.Provider value={{ w, snap, busy, run }}>
      <header>
        <div className="logo"><Sprite name="common" size={22} color="#6ef0d2" />Monomons</div>
        <nav aria-label="Main">
          {(Object.keys(SCREENS) as Tab[]).map((t) => (
            <button key={t} aria-current={t === tab ? "page" : undefined} onClick={() => setTab(t)}>{t}</button>
          ))}
        </nav>
        <div className="balances">
          {LOCAL && (
            <select aria-label="Chain" value={RPC} onChange={(e) => { location.search = `?rpc=${encodeURIComponent(e.target.value)}`; }} title="Local chains. The demo chain has hero fixtures preloaded; the live one has only what reveal can mint.">
              {!CHAINS.some(([u]) => u === RPC) && <option value={RPC}>{RPC}</option>}
              {CHAINS.map(([u, l]) => <option key={u} value={u}>{l}</option>)}
            </select>
          )}
          {w && snap && <>
            <span className="bal"><MonoIcon /><b className="num">{snap.mono.toFixed(2)}</b><span className="dim"> MONO</span></span>
            {snap.player && <span className="bal" title="Stardust: free, never tradable"><b className="num">✧ {snap.player.stardust.toFixed(0)}</b><span className="dim"> Stardust</span></span>}
            <span><span className="dim">SOL </span><b className="num">{snap.sol.toFixed(3)}</b></span>
          </>}
          {w ? (
            <button className="btn2" onClick={() => { localStorage.removeItem("monomons-wallet"); setW(null); }} title="Disconnect">
              <span className="num">{short(w.publicKey)}</span> <span className="dim">· {w.kind}</span>
            </button>
          ) : (
            <>
              {LOCAL && <>
                <button className="btn2" onClick={() => connect("demo")}>Demo player</button>
                <button className="btn2" onClick={() => connect("rival")} title="The seeded opponent, for duels">Rival</button>
              </>}
              <button className="btn2" onClick={() => connect("burner")}>Burner wallet</button>
              <button className="btn" style={{ minHeight: 36 }} onClick={() => connect("phantom")}>Connect Phantom</button>
            </>
          )}
        </div>
      </header>
      <main>
        {snap && !snap.config && <div className="notice">The program is not initialized on <span className="num">{RPC}</span>. Run <span className="num">scripts/localnet/seed-v4.mjs</span> first.</div>}
        {w && snap?.config && !snap.registered && tab !== "Wallet" && (
          <div className="notice">New here? <a href="#Wallet" onClick={() => setTab("Wallet")}>Register in Wallet</a> to get your three loaner heroes, then buy MONO to summon.</div>
        )}
        <Screen />
      </main>
      <OnboardingLayer tab={tab} goTo={setTab} connect={() => connect("phantom")} playInstantly={() => connect("burner")} />
      {status && (
        <div className={`status${status.error ? " err" : ""}`} role="status">
          {status.text}{" "}
          {status.sig && <a href={explorer(status.sig)} target="_blank" rel="noreferrer">View transaction</a>}{" "}
          {!busy && <button className="btn2" style={{ minHeight: 24, marginLeft: 8 }} onClick={() => setStatus(null)}>Dismiss</button>}
        </div>
      )}
    </AppCtx.Provider>
  );
}

/** Shown in place of a screen's actions until a wallet is connected. */
export function NeedWallet() {
  return <div className="empty">Connect a wallet to play. The burner wallet works without an extension.</div>;
}
