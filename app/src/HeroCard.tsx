import type { CSSProperties, ReactNode } from "react";
import "./cards.css";
import { artUrl, cap, heroMeta, kitRows, rarityClass } from "./heroes";
import { LORE } from "./lore";
import { explorerAddress } from "./chain";
import { useEquipped } from "./cosmetics";
import { ElementSigil, TIER_COLOR } from "./ui";
import "./screens/shop.css";
import type { Character, Hero } from "./v4";

export const Star = ({ size = 10 }: { size?: number }) => (
  <svg width={size} height={size} viewBox="0 0 7 7" aria-hidden="true" shapeRendering="crispEdges">
    <path d="M3 0h1v2h3v1h-1v1h1v1h-2v2h-1v-1h-1v1h-1v-2h-2v-1h1v-1h-1v-1h3z" fill="currentColor" />
  </svg>
);

const ICON = {
  hp: <path d="M6 10.5L1.8 6.2a2.4 2.4 0 0 1 3.4-3.4L6 3.6l.8-.8a2.4 2.4 0 0 1 3.4 3.4z" fill="#d8473b" />,
  atk: <path d="M9.5 1.5l1 1-5 5-1-1zM3.5 6.5l2 2-1.2 1.2-.8-.8-1.5 1.5-.7-.7 1.5-1.5-.8-.8z" fill="#f3a24a" />,
  def: <path d="M6 1l4.5 1.5v3.5c0 2.5-2 4.2-4.5 5-2.5-.8-4.5-2.5-4.5-5V2.5z" fill="#6fa0ff" />,
  spd: <path d="M7 1L2.5 7H6l-1 4 4.5-6H6z" fill="#7fe0b0" />,
};

const STAT_MAX = { hp: 180, atk: 30, def: 30, spd: 30 };
const STAT_COLOR = { hp: "#d8473b", atk: "#f3a24a", def: "#6fa0ff", spd: "#7fe0b0" };

/** One labelled stat with a bar scaled to the roster's ceiling for that stat. */
export const Stat = ({ k, v }: { k: keyof typeof ICON; v: number }) => (
  <div className="tcg-stat" aria-label={`${k.toUpperCase()} ${v}`}>
    <svg width="10" height="10" viewBox="0 0 12 12" aria-hidden="true">{ICON[k]}</svg>
    <span className="sk">{k}</span>
    <span className="sb"><i style={{ width: `${Math.min(100, (v / STAT_MAX[k]) * 100)}%`, background: STAT_COLOR[k] }} /></span>
    <b className="num">{v}</b>
  </div>
);

export const HeroArt = ({ id, size, stars }: { id: number; size: number; stars: Hero["stars"] }) => (
  <img className="art" src={artUrl(id)} height={size} alt="" style={{ imageRendering: "pixelated", maxWidth: "100%", filter: `drop-shadow(0 0 ${size / 14}px ${TIER_COLOR[stars - 2]}99)` }} />
);

/**
 * One hero as a trading card: art, stars, base stats and the three ability slots.
 * `c` is the owned copy (adds the serial and its tags); `children` render in a tray under the card.
 */
export function HeroCard({ hero, c, supply, art = 150, kit = true, frame, children }: { hero: Hero; c?: Pick<Character, "serial" | "listed" | "inBattle"> & Partial<Pick<Character, "constellation" | "loaner" | "soulbound" | "pk" | "banner">>; supply?: number; art?: number; kit?: boolean; /** A cosmetic frame id. Absent: the frame the player has equipped. null: none (cards that are not theirs). */ frame?: number | null; children?: ReactNode }) {
  const meta = heroMeta(hero.id);
  const equipped = useEquipped().frame?.id;
  const worn = frame === undefined ? equipped : frame ?? undefined;
  return (
    <div className={`gx card tcg ${rarityClass(hero.stars)}`} style={{ "--art": `${art}px` } as CSSProperties} data-hero={hero.id} data-frame={worn}>
      <div className="tcg-frame">
        <div className="tcg-face">
          <div className="tcg-top">
            <span className="tcg-name">{meta.name}</span>
            <ElementSigil element={hero.element} size={22} />
          </div>
          <div className="tcg-stars" role="img" aria-label={`${hero.stars} star`}>{Array.from({ length: hero.stars }, (_, i) => <Star key={i} />)}</div>
          <div className="tcg-art">
            <HeroArt id={hero.id} size={art} stars={hero.stars} />
            {hero.stars >= 4 && <div className="tcg-holo" />}
            <div className="tcg-ribbon">{meta.role} · {cap(hero.element)}</div>
          </div>
          <div className="tcg-stats">
            <Stat k="hp" v={hero.stats.hp} /><Stat k="atk" v={hero.stats.atk} /><Stat k="def" v={hero.stats.def} /><Stat k="spd" v={hero.stats.spd} />
          </div>
          {kit && (
            <ul className="tcg-kit">
              {kitRows(hero.kit).map((r) => (
                <li key={r.key} data-slot={r.key}>
                  <span className="k">{r.name} <i>{r.meta}</i></span>
                  <span className="t">{r.text}</span>
                </li>
              ))}
            </ul>
          )}
          {kit && LORE[hero.id] && (
            <div className="tcg-lore">
              <span className="k">{LORE[hero.id].faction}</span>
              <p>{LORE[hero.id].bio}</p>
              <q>{LORE[hero.id].voice}</q>
            </div>
          )}
          {c?.pk && <div className="tcg-verify"><a href={`#Verify/${c.pk.toBase58()}`} data-verify-app title="Read this hero's account from chain and check who owns it">Verify on-chain</a><a href={explorerAddress(c.pk)} target="_blank" rel="noreferrer" data-verify title="Raw view on Solana Explorer">Explorer</a>{c.banner && <a href={explorerAddress(c.banner)} target="_blank" rel="noreferrer" title="The banner (deck) account this hero was minted from">Deck</a>}</div>}
          <div className="tcg-foot">
            <span className="num">{c ? `#${c.serial}${supply ? ` of ${supply}` : ""}` : `${hero.stars}★ hero`}</span>
            <span style={{ display: "flex", gap: 4 }}>
              {c?.loaner && <span className="tcg-tag loan" title="A free starter copy: it can battle, but never be listed, wagered or ascended">Loaner</span>}
              {c?.soulbound && <span className="tcg-tag loan" title="Summoned with Stardust: it can battle, ascend and fuse, but never be listed">Soulbound</span>}
              {c && (c.constellation ?? 0) > 0 && <span className="tcg-tag con" title={`Constellation ${c.constellation}`}>C{c.constellation}</span>}
              {c?.listed && <span className="tcg-tag">Listed</span>}
              {c?.inBattle && <span className="tcg-tag bat">In battle</span>}
            </span>
          </div>
        </div>
      </div>
      {children && <div className="tcg-tray">{children}</div>}
    </div>
  );
}
