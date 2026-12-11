import { useState } from "react";
import { useApp, NeedWallet } from "../App";
import { buy, cancelListing, list } from "../actions";
import { TIERS, mono, short, type Character } from "../chain";
import { TcgCard } from "../HeroCard";
import "./market.css";

function ListControl({ c }: { c: Character }) {
  const { w, busy, run } = useApp();
  const [price, setPrice] = useState(10);
  if (c.inBattle) return null;
  if (c.listed) return <button className="gx-btn danger sm" disabled={busy} onClick={() => run("Cancel listing", () => cancelListing(w!, c))}>Cancel listing</button>;
  return (
    <div className="mk-list">
      <div className="mk-field">
        <input className="num" type="number" min={0.01} step={0.01} value={price} onChange={(e) => setPrice(Number(e.target.value))} aria-label="Price in USDC" /><span>USDC</span>
      </div>
      <button className="gx-btn ghost sm" disabled={busy || price <= 0} onClick={() => run("List", () => list(w!, c, price))}>List</button>
    </div>
  );
}

const FILTERS = ["All", ...TIERS, "Listed"] as const;
type Filter = (typeof FILTERS)[number];
const keep = (f: Filter) => (c: Character) => f === "All" || (f === "Listed" ? c.listed : TIERS[c.tier] === f);

export default function MarketScreen() {
  const { w, snap, busy, run } = useApp();
  const [filter, setFilter] = useState<Filter>("All");
  const fee = snap?.config ? snap.config.resaleFeeBps / 100 : 0;
  const mine = snap?.mine ?? [];
  const shown = mine.filter(keep(filter));
  const others = (snap?.listings ?? []).filter((l) => !w || !l.seller.equals(w.publicKey));
  const floor = (t: number) => others.filter((l) => l.character.tier === t).reduce<number | null>((m, l) => (m === null ? mono(l.price) : Math.min(m, mono(l.price))), null);

  return (
    <div className="gx mk">
      <section className="gx-panel panel">
        <div className="gx-head">
          <h2>Your collection</h2>
          <div className="mk-tabs" role="group" aria-label="Filter by tier">
            {FILTERS.map((f) => <button key={f} className="mk-tab" aria-pressed={filter === f} onClick={() => setFilter(f)}>{f}</button>)}
          </div>
          <span className="rule" />
          <span className="meta">{shown.length} of {mine.length} monomons</span>
        </div>
        {!w ? <NeedWallet /> : mine.length ? (
          shown.length ? (
            <div className="mk-grid">{shown.map((c) => <TcgCard key={c.pk.toBase58()} c={c}><div className="mk-tray"><ListControl c={c} /></div></TcgCard>)}</div>
          ) : <div className="gx-empty">No {filter.toLowerCase()} monomons.</div>
        ) : <div className="gx-empty">No monomons yet. Pull one on the Banner tab.</div>}
      </section>
      <section className="gx-panel panel">
        <div className="gx-head">
          <h2>Marketplace</h2><span className="rule" />
          <span className="meta">{fee}% resale fee to the treasury</span>
        </div>
        {others.length ? (
          <div className="mk-grid">
            {others.map((l) => {
              const dear = (snap?.usdc ?? 0) < mono(l.price);
              return (
                <TcgCard key={l.pk.toBase58()} c={l.character}>
                  <div className="mk-tray">
                    <div className="mk-price"><b>{mono(l.price).toFixed(2)}</b><span>USDC · by <span className="num">{short(l.seller)}</span></span></div>
                    {w && <button className="gx-btn" disabled={busy || dear} onClick={() => run("Buy", () => buy(w, snap!, l))}>{dear ? "Not enough USDC" : "Buy"}</button>}
                  </div>
                </TcgCard>
              );
            })}
          </div>
        ) : <div className="gx-empty">Nothing listed by other players.</div>}
        <div className="mk-floors">
          {TIERS.map((t, i) => floor(i) !== null && <span key={t}>Floor {t} <b className={`r${i}`} style={{ color: "var(--hi)" }}>{floor(i)!.toFixed(2)} USDC</b></span>)}
        </div>
      </section>
    </div>
  );
}
