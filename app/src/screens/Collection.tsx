import { useState } from "react";
import { useApp, NeedWallet } from "../App";
import { buy, cancelListing, list } from "../actions";
import { HeroCard } from "../HeroCard";
import { short } from "../chain";
import { MonoIcon } from "../ui";
import type { Character, Snapshot } from "../v4";
import "./market.css";

function ListControl({ c }: { c: Character }) {
  const { w, busy, run } = useApp();
  const [price, setPrice] = useState(10);
  if (c.inBattle) return null;
  if (c.listed) return <button className="gx-btn danger sm" disabled={busy} onClick={() => run("Cancel listing", () => cancelListing(w!, c))}>Cancel listing</button>;
  return (
    <div className="mk-list">
      <div className="mk-field">
        <input className="num" type="number" min={0.01} step={0.01} value={price} onChange={(e) => setPrice(Number(e.target.value))} aria-label="Price in MONO" /><span>MONO</span>
      </div>
      <button className="gx-btn ghost sm" disabled={busy || price <= 0} onClick={() => run("List", () => list(w!, c, price))}>List</button>
    </div>
  );
}

const FILTERS = ["All", "5★", "4★", "3★", "Listed"] as const;
type Filter = (typeof FILTERS)[number];
const keep = (snap: Snapshot, f: Filter) => (c: Character) =>
  f === "All" || (f === "Listed" ? c.listed : `${snap.heroes.get(c.heroId)?.stars}★` === f);
const byRank = (snap: Snapshot) => (a: Character, b: Character) =>
  (snap.heroes.get(b.heroId)?.stars ?? 0) - (snap.heroes.get(a.heroId)?.stars ?? 0) || a.heroId - b.heroId || a.serial - b.serial;

export default function CollectionScreen() {
  const { w, snap, busy, run } = useApp();
  const [filter, setFilter] = useState<Filter>("All");
  if (!snap) return <div className="gx-empty">Loading…</div>;
  const supply = (c: Character) => snap.banner?.slots.find((s) => s.heroId === c.heroId)?.supply;
  const card = (c: Character, tray: React.ReactNode) => {
    const hero = snap.heroes.get(c.heroId);
    return hero ? <HeroCard key={c.pk.toBase58()} hero={hero} c={c} supply={supply(c)}>{tray}</HeroCard> : null;
  };
  const mine = [...snap.mine].sort(byRank(snap));
  const shown = mine.filter(keep(snap, filter));
  const others = snap.listings.filter((l) => !w || !l.seller.equals(w.publicKey));
  const fee = snap.config ? snap.config.resaleFeeBps / 100 : 0;

  return (
    <div className="gx mk">
      <section className="gx-panel panel">
        <div className="gx-head">
          <h2>Your heroes</h2>
          <div className="mk-tabs" role="group" aria-label="Filter by rarity">
            {FILTERS.map((f) => <button key={f} className="mk-tab" aria-pressed={filter === f} onClick={() => setFilter(f)}>{f}</button>)}
          </div>
          <span className="rule" />
          <span className="meta">{shown.length} of {mine.length} heroes</span>
        </div>
        {!w ? <NeedWallet /> : mine.length ? (
          shown.length ? (
            <div className="mk-grid">{shown.map((c) => card(c, <div className="mk-tray"><ListControl c={c} /></div>))}</div>
          ) : <div className="gx-empty">No {filter} heroes.</div>
        ) : <div className="gx-empty">No heroes yet. Head to Summon to call your first.</div>}
      </section>
      <section className="gx-panel panel">
        <div className="gx-head"><h2>Marketplace</h2><span className="rule" /><span className="meta">{fee}% fee, paid in MONO</span></div>
        {others.length ? (
          <div className="mk-grid">
            {others.map((l) => {
              const dear = snap.mono < l.price;
              return card(l.character, (
                <div className="mk-tray">
                  <div className="mk-price"><b><MonoIcon /> {l.price.toFixed(2)}</b><span>MONO · by <span className="num">{short(l.seller)}</span></span></div>
                  {w && <button className="gx-btn" disabled={busy || dear} onClick={() => run("Buy", () => buy(w, snap, l))}>{dear ? "Not enough MONO" : "Buy"}</button>}
                </div>
              ));
            })}
          </div>
        ) : <div className="gx-empty">Nothing listed by other players.</div>}
      </section>
    </div>
  );
}
