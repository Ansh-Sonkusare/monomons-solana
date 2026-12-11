import type { CSSProperties, ReactNode } from "react";
import "./cards.css";
import { TIERS, short, type Character } from "./chain";
import { CharSprite, monsterName } from "./ui";

const Star = () => (
  <svg width="10" height="10" viewBox="0 0 7 7" aria-hidden="true" shapeRendering="crispEdges">
    <path d="M3 0h1v2h3v1h-1v1h1v1h-2v2h-1v-1h-1v1h-1v-2h-2v-1h1v-1h-1v-1h3z" fill="currentColor" />
  </svg>
);

const ICON = {
  hp: <path d="M6 10.5L1.8 6.2a2.4 2.4 0 0 1 3.4-3.4L6 3.6l.8-.8a2.4 2.4 0 0 1 3.4 3.4z" fill="#d8473b" />,
  atk: <path d="M9.5 1.5l1 1-5 5-1-1zM3.5 6.5l2 2-1.2 1.2-.8-.8-1.5 1.5-.7-.7 1.5-1.5-.8-.8z" fill="#f3a24a" />,
  def: <path d="M6 1l4.5 1.5v3.5c0 2.5-2 4.2-4.5 5-2.5-.8-4.5-2.5-4.5-5V2.5z" fill="#6fa0ff" />,
  spd: <path d="M7 1L2.5 7H6l-1 4 4.5-6H6z" fill="#7fe0b0" />,
};

export const Stat = ({ k, v }: { k: keyof typeof ICON; v: number }) => (
  <span title={k.toUpperCase()} aria-label={`${k.toUpperCase()} ${v}`}>
    <svg width="10" height="10" viewBox="0 0 12 12" aria-hidden="true">{ICON[k]}</svg>
    {v}
  </span>
);

/** One character as a trading card. Rarity frame follows the tier; `children` render in a tray under the card. */
export function TcgCard({ c, art = 104, children }: { c: Character; art?: number; children?: ReactNode }) {
  return (
    <div className={`gx card tcg r${c.tier}`} style={{ "--art": `${art}px` } as CSSProperties}>
      <div className="tcg-frame">
        <div className="tcg-face">
          <div className="tcg-top">
            <span className="tcg-name">{monsterName(c)}</span>
            <span className="tcg-gem" aria-hidden="true" />
          </div>
          <div className="tcg-stars" aria-hidden="true">{Array.from({ length: c.tier + 1 }, (_, i) => <Star key={i} />)}</div>
          <div className="tcg-art">
            <CharSprite c={c} size={art} />
            {c.tier >= 2 && <div className="tcg-holo" />}
            <div className="tcg-ribbon">{TIERS[c.tier]}</div>
          </div>
          <div className="tcg-stats">
            <Stat k="hp" v={c.stats.hp} /><Stat k="atk" v={c.stats.atk} /><Stat k="def" v={c.stats.def} /><Stat k="spd" v={c.stats.spd} />
          </div>
          <div className="tcg-foot">
            <span className="num">{short(c.pk)}</span>
            <span style={{ display: "flex", gap: 4 }}>
              {c.listed && <span className="tcg-tag">Listed</span>}
              {c.inBattle && <span className="tcg-tag bat">In battle</span>}
            </span>
          </div>
        </div>
      </div>
      {children && <div className="tcg-tray">{children}</div>}
    </div>
  );
}
