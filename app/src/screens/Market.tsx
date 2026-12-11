import { useState } from "react";
import { useApp, NeedWallet } from "../App";
import { buy, cancelListing, list } from "../actions";
import { mono, short, type Character } from "../chain";
import { CharCard, Panel } from "../ui";

function ListControl({ c }: { c: Character }) {
  const { w, busy, run } = useApp();
  const [price, setPrice] = useState(10);
  if (c.inBattle) return null;
  if (c.listed) return <button className="btn2 danger" disabled={busy} onClick={() => run("Cancel listing", () => cancelListing(w!, c))}>Cancel listing</button>;
  return (
    <div className="row">
      <div className="field" style={{ flex: 1, minHeight: 36 }}>
        <input className="num" type="number" min={0.01} step={0.01} value={price} onChange={(e) => setPrice(Number(e.target.value))} aria-label="Price in USDC" /><span>USDC</span>
      </div>
      <button className="btn2" disabled={busy || price <= 0} onClick={() => run("List", () => list(w!, c, price))}>List</button>
    </div>
  );
}

export default function MarketScreen() {
  const { w, snap, busy, run } = useApp();
  const fee = snap?.config ? snap.config.resaleFeeBps / 100 : 0;
  const others = (snap?.listings ?? []).filter((l) => !w || !l.seller.equals(w.publicKey));
  return (
    <>
      <Panel title="Your collection" right={<span className="dim">{snap?.mine.length ?? 0} monomons</span>}>
        {!w ? <NeedWallet /> : snap?.mine.length ? (
          <div className="grid">{snap.mine.map((c) => <CharCard key={c.pk.toBase58()} c={c}><ListControl c={c} /></CharCard>)}</div>
        ) : <div className="empty">No monomons yet. Pull one on the Banner tab.</div>}
      </Panel>
      <Panel title="Marketplace" right={<span className="dim">{fee}% resale fee to the treasury</span>}>
        {others.length ? (
          <div className="grid">
            {others.map((l) => (
              <CharCard key={l.pk.toBase58()} c={l.character}>
                <div className="row" style={{ justifyContent: "space-between" }}>
                  <span><span className="num">{mono(l.price).toFixed(2)}</span> <span className="dim">USDC</span></span>
                  <span className="dim num" style={{ fontSize: 12 }}>by {short(l.seller)}</span>
                </div>
                {w && <button className="btn" disabled={busy || (snap?.usdc ?? 0) < mono(l.price)} onClick={() => run("Buy", () => buy(w, snap!, l))}>
                  {(snap?.usdc ?? 0) < mono(l.price) ? "Not enough USDC" : "Buy"}
                </button>}
              </CharCard>
            ))}
          </div>
        ) : <div className="empty">Nothing listed by other players.</div>}
      </Panel>
    </>
  );
}
