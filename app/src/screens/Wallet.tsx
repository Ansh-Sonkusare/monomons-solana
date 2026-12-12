import { useEffect, useState } from "react";
import { useApp, NeedWallet } from "../App";
import { airdrop, buyMono, claimUsername, nameProblem, register, releaseUsername } from "../actions";
import { connection, short, type Wallet } from "../chain";
import { PDA, type Snapshot } from "../v4";
import { MonoIcon, Panel } from "../ui";
import { FaucetButton } from "../wallet";

export default function WalletScreen() {
  const { w, snap, busy, run } = useApp();
  const [amount, setAmount] = useState(50);
  if (!w) return <Panel title="Wallet"><NeedWallet /></Panel>;
  const price = snap?.config?.monoPrice ?? 0;
  const cost = amount * price;
  return (
    <div className="cols">
      <div style={{ display: "grid", gap: 16 }}>
        <Panel title="Balances">
          <table>
            <thead><tr><th>Asset</th><th className="r">Balance</th><th /></tr></thead>
            <tbody>
              <tr><td>SOL <span className="dim">(fees)</span></td><td className="r num">{snap?.sol.toFixed(4)}</td>
                <td className="r"><button className="btn2" disabled={busy} onClick={() => run("Airdrop 1 SOL", () => airdrop(w))}>Airdrop</button></td></tr>
              <tr><td>USDC <span className="dim">(test, buys MONO)</span></td><td className="r num">{snap?.usdc.toFixed(2)}</td><td className="r"><FaucetButton /></td></tr>
              <tr><td><MonoIcon /> MONO <span className="dim">(game token)</span></td><td className="r num">{snap?.mono.toFixed(2)}</td><td /></tr>
              {snap?.player && <tr><td>✧ Stardust <span className="dim">(free, summons on the main banner)</span></td><td className="r num">{snap.player.stardust.toFixed(0)}</td><td /></tr>}
              {snap?.player && <tr><td>Shards <span className="dim">(from fusing, <a href="#Shop">spend in the Shop</a>)</span></td><td className="r num">{snap.player.shards}</td><td /></tr>}
            </tbody>
          </table>
          <div className="label">Address <span className="num">{w.publicKey.toBase58()}</span></div>
          {w.kind === "burner" && <div className="label">This burner wallet's key is stored only in this browser. Use it on test networks only.</div>}
        </Panel>
        <Panel title="Player">
          {snap?.registered ? (
            <div className="row"><span className="up">Registered</span><span className="dim">· {short(w.publicKey)}</span></div>
          ) : (
            <>
              <div className="dim">Registering creates your player record and lends you three starter heroes{snap?.config?.starterGrant ? ` plus ${snap.config.starterGrant} MONO` : ""}. Buy MONO below to summon.</div>
              <button className="btn" disabled={busy || !snap?.config} onClick={() => run("Register", () => register(w, snap!))}>Register</button>
            </>
          )}
        </Panel>
        {snap?.registered && <NameCard w={w} snap={snap} />}
      </div>
      <Panel title="MONO shop">
        <label className="label" htmlFor="amt">Amount</label>
        <div className="field"><input id="amt" className="num" type="number" min={1} value={amount} onChange={(e) => setAmount(Number(e.target.value))} /><span>MONO</span></div>
        <table><tbody>
          <tr><td className="dim">Price</td><td className="r num">{price} USDC / MONO</td></tr>
          <tr><td className="dim">You pay</td><td className="r num">{cost.toFixed(2)} USDC</td></tr>
        </tbody></table>
        <button className="btn" disabled={busy || !snap?.registered || amount <= 0 || cost > (snap?.usdc ?? 0)} onClick={() => run(`Buy ${amount} MONO`, () => buyMono(w, snap!, amount))}>
          {cost > (snap?.usdc ?? 0) ? "Not enough USDC" : `Buy ${amount} MONO`}
        </button>
        {cost > (snap?.usdc ?? 0) && <FaucetButton />}
      </Panel>
    </div>
  );
}

type Availability = "checking" | "available" | "taken";

/** Claim one unique name for this wallet. Availability is the name's PDA: it exists once someone holds it. */
function NameCard({ w, snap }: { w: Wallet; snap: Snapshot }) {
  const { busy, run } = useApp();
  const mine = snap.names.get(w.publicKey.toBase58());
  const [name, setName] = useState("");
  const [state, setState] = useState<Availability>("checking");
  const problem = name ? nameProblem(name) : null;
  useEffect(() => {
    if (!name || problem) return;
    setState("checking");
    let live = true;
    const t = setTimeout(() => connection.getAccountInfo(PDA.username(name)).then((a) => live && setState(a ? "taken" : "available")), 250);
    return () => { live = false; clearTimeout(t); };
  }, [name, problem]);

  if (mine) return (
    <Panel title="Your name">
      <div className="row"><b data-my-name>{mine}</b><span className="dim">· shown instead of {short(w.publicKey)} on the ladder, matches and the market</span></div>
      <div className="dim">Releasing frees the name for anyone at once and refunds its rent. You can then claim another.</div>
      <button className="btn2" disabled={busy} onClick={() => run("Release name", () => releaseUsername(w, mine))}>Release name</button>
    </Panel>
  );
  const status = !name ? "3 to 16 letters, digits or _. Case is kept for display; uniqueness ignores case." : problem ?? (state === "checking" ? "Checking…" : state === "available" ? "Available" : "Taken");
  return (
    <Panel title="Claim your name">
      <label className="label" htmlFor="uname">Name</label>
      <div className="field"><input id="uname" maxLength={16} value={name} autoComplete="off" spellCheck={false} onChange={(e) => setName(e.target.value.trim())} /></div>
      <div className={!name ? "dim" : !problem && state === "available" ? "up" : "dim"} data-name-status={!name ? "empty" : problem ? "bad" : state}>{status}</div>
      <button className="btn" disabled={busy || !name || !!problem || state !== "available"} onClick={() => run("Claim name", () => claimUsername(w, name))}>Claim name</button>
    </Panel>
  );
}
