import { useState } from "react";
import type { PublicKey } from "@solana/web3.js";
import { useApp, NeedWallet } from "../App";
import { pull, reveal } from "../actions";
import { TIERS, mono, short } from "../chain";
import { Bar, CharCard, Panel, Sprite, TIER_COLOR } from "../ui";

export default function BannerScreen() {
  const { w, snap, busy, run } = useApp();
  const [last, setLast] = useState<PublicKey | null>(null);
  const banner = snap?.banner;
  const price = banner ? mono(banner.price) : 0;
  const revealed = last && snap?.characters.get(last.toBase58());
  const soldOut = banner ? banner.tiers.every((t) => t.minted >= t.supply) : false;

  return (
    <div className="cols">
      <Panel title="Genesis banner" right={<span className="dim num">{price} MONO / pull</span>}>
        <div className="reveal">
          {revealed ? (
            <>
              <div className="label">You pulled</div>
              <div style={{ width: 240 }}><CharCard c={revealed} /></div>
            </>
          ) : (
            <>
              <Sprite name="mystery" size={120} color="#6ef0d2" />
              <div className="dim">Each pull burns {price} MONO. A Switchboard oracle reveals the tier and stats.</div>
            </>
          )}
        </div>
        {!w ? <NeedWallet /> : (
          <button className="btn" disabled={busy || !banner || !snap?.registered || (snap?.mono ?? 0) < price || soldOut}
            onClick={async () => { const c = await run("Pull", (stage) => pull(w, stage)); if (c) setLast(c); }}>
            {soldOut ? "Sold out" : (snap?.mono ?? 0) < price ? "Not enough MONO" : `Pull for ${price} MONO`}
          </button>
        )}
        {w && !!snap?.pendingPulls.length && (
          <div style={{ display: "grid", gap: 8 }}>
            <div className="label">Unrevealed pulls (the reveal failed or was interrupted)</div>
            {snap.pendingPulls.map((p) => (
              <div className="row" key={p.pk.toBase58()}>
                <span className="num dim">{short(p.pk)}</span>
                <button className="btn2" disabled={busy} onClick={async () => { const c = await run("Reveal", (stage) => reveal(w, p.pk, p.randomness, stage)); if (c) setLast(c); }}>Reveal</button>
              </div>
            ))}
          </div>
        )}
      </Panel>
      <Panel title="Odds and supply">
        <table>
          <thead><tr><th>Tier</th><th className="r">Odds</th><th className="r">Minted</th></tr></thead>
          <tbody>
            {banner?.tiers.map((t, i) => (
              <tr key={i}>
                <td><span className={`tier t${i}`}>{TIERS[i]}</span></td>
                <td className="r num">{(t.oddsBps / 100).toFixed(1)}%</td>
                <td className="r" style={{ width: 120 }}>
                  <div className="num" style={{ fontSize: 12 }}>{t.minted} / {t.supply}</div>
                  <Bar value={t.minted} max={t.supply} color={TIER_COLOR[i]} />
                </td>
              </tr>
            ))}
          </tbody>
        </table>
        {banner && <div className="label">{banner.pending} pulls awaiting reveal across all players. A sold-out tier rolls to the nearest tier with supply.</div>}
      </Panel>
    </div>
  );
}
