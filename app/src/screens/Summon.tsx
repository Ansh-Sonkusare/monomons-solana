import { useApp } from "../App";
import { heroMeta } from "../heroes";
import "./summon.css";

export default function SummonScreen() {
  const { snap } = useApp();
  const banner = snap?.banner;
  if (!banner) return <div className="gx-empty">No banner on this chain yet. Run scripts/localnet/seed-v4.mjs.</div>;
  return (
    <div className="gx sm">
      <section className="gx-panel">
        <div className="gx-head"><h2>Deck</h2><span className="rule" /><span className="meta">{banner.price} MONO a pull</span></div>
        <div className="sm-deck">
          {[...banner.slots].sort((a, b) => b.stars - a.stars || a.heroId - b.heroId).map((s) => (
            <div key={s.heroId} className={`sm-row r${s.stars - 2}`} data-hero={s.heroId}>
              <span className="tcg-gem" aria-hidden="true" />
              <span className="sm-name">{heroMeta(s.heroId).name}{s.heroId === banner.featured && <b className="sm-feat">Featured</b>}</span>
              <span className="sm-stars">{s.stars}★</span>
              <span className="num sm-left">{s.supply - s.minted} / {s.supply}</span>
            </div>
          ))}
        </div>
      </section>
    </div>
  );
}
