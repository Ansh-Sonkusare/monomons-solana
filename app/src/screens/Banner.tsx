import { useState } from "react";
import type { PublicKey } from "@solana/web3.js";
import { useApp, NeedWallet } from "../App";
import { pull, reveal } from "../actions";
import { TIERS, mono, short } from "../chain";
import { Sprite } from "../ui";
import { TcgCard } from "../HeroCard";
import "./banner.css";

const MOTES = [18, 34, 50, 66, 82];

export default function BannerScreen() {
  const { w, snap, busy, run } = useApp();
  const [last, setLast] = useState<PublicKey | null>(null);
  const banner = snap?.banner;
  const price = banner ? mono(banner.price) : 0;
  const revealed = last && snap?.characters.get(last.toBase58());
  const soldOut = banner ? banner.tiers.every((t) => t.minted >= t.supply) : false;
  const broke = (snap?.mono ?? 0) < price;
  const doPull = async () => { if (w) { const c = await run("Pull", (stage) => pull(w, stage)); if (c) setLast(c); } };

  return (
    <div className="gx bn">
      <div className="bn-left">
        <div className="bn-splash">
          <div className="bn-rays" /><div className="bn-glow" />
          {MOTES.map((x, i) => <span key={x} className="bn-mote" style={{ left: `${x}%`, animationDelay: `${-i * 1.2}s` }} />)}
          {["tl", "tr", "bl", "br"].map((c) => <span key={c} className={`bn-corner ${c}`} />)}
          <div className="bn-title">
            <div className="bn-kicker">Summon</div>
            <h1 className="bn-h1">Genesis Banner</h1>
          </div>
          <div className="bn-mystery">
            <Sprite name="mystery" size={132} color="#d8473b" />
            <p>Each pull burns {price} MONO. A Switchboard oracle then reveals the tier and stats, and the character is yours on chain.</p>
          </div>
          <div className="bn-cta">
            <span className="bn-price"><b>{price}</b> MONO / pull</span>
            {!w ? <NeedWallet /> : (
              <button className="gx-btn" disabled={busy || !banner || !snap?.registered || broke || soldOut} onClick={doPull}>
                {soldOut ? "Sold out" : broke ? "Not enough MONO" : `Pull for ${price} MONO`}
              </button>
            )}
          </div>
          {revealed && (
            <div className={`bn-reveal r${revealed.tier}`}>
              <div className="bn-reveal-glow" />
              <div className="bn-kicker">You summoned a {TIERS[revealed.tier]}</div>
              <div className="bn-reveal-card"><TcgCard c={revealed} art={132} /></div>
              <div className="bn-reveal-actions">
                <button className="gx-btn ghost" onClick={() => setLast(null)}>Close</button>
                <button className="gx-btn" disabled={busy || broke || soldOut} onClick={() => { setLast(null); doPull(); }}>Pull again</button>
              </div>
            </div>
          )}
        </div>
        {w && !!snap?.pendingPulls.length && (
          <section className="gx-panel">
            <div className="gx-head"><h2>Unrevealed pulls</h2><span className="rule" /></div>
            <p className="bn-note">The reveal failed or was interrupted. Reveal them to claim your characters.</p>
            <div className="bn-pending">
              {snap.pendingPulls.map((p) => (
                <div className="row" key={p.pk.toBase58()}>
                  <span className="num" style={{ color: "#a89c86" }}>{short(p.pk)}</span>
                  <button className="gx-btn sm" disabled={busy} onClick={async () => { const c = await run("Reveal", (stage) => reveal(w, p.pk, p.randomness, stage)); if (c) setLast(c); }}>Reveal</button>
                </div>
              ))}
            </div>
          </section>
        )}
      </div>
      <section className="gx-panel">
        <div className="gx-head"><h2>Odds and supply</h2><span className="rule" /></div>
        {banner?.tiers.map((t, i) => {
          const out = t.minted >= t.supply;
          return (
            <div key={i} className={`bn-tier r${i}${out ? " out" : ""}`}>
              <span className="tcg-gem" aria-hidden="true" />
              <span className="bn-tier-name">{TIERS[i]}</span>
              <span className="bn-tier-odds">{(t.oddsBps / 100).toFixed(1)}%</span>
              <div className="bn-tier-bar">
                <div className="bn-bar"><div style={{ width: `${Math.min(100, (t.minted / Math.max(1, t.supply)) * 100)}%` }} /></div>
                <div className="line"><span>Minted</span><b className="num">{out ? "Sold out · " : ""}{t.minted} / {t.supply}</b></div>
              </div>
            </div>
          );
        })}
        {banner && <p className="bn-note">{banner.pending} pulls awaiting reveal across all players. A sold-out tier rolls to the nearest tier with supply.</p>}
      </section>
    </div>
  );
}
