import { useApp, NeedWallet } from "../App";
import { buyCosmetic } from "../actions";
import { TitleTag, defOf, setEquip, useEquipped, type CosmeticDef } from "../cosmetics";
import { HeroCard } from "../HeroCard";
import { MonoIcon } from "../ui";
import type { CosmeticRec, Snapshot } from "../v4";
import "./shop.css";

/** The item on a sample: a frame on a hero card, a title beside a name. */
function Preview({ def, snap }: { def: CosmeticDef; snap: Snapshot }) {
  if (def.slot === "title") return <div className="cs-sample"><span className="cs-name">Wanderer<TitleTag def={def} /></span></div>;
  const hero = snap.heroes.get(101) ?? [...snap.heroes.values()][0];
  return hero ? <div className="cs-sample card-sample"><HeroCard hero={hero} art={64} kit={false} frame={def.id} /></div> : <div className="cs-sample" />;
}

function Item({ rec, def, snap }: { rec: CosmeticRec; def: CosmeticDef; snap: Snapshot }) {
  const { w, busy, run } = useApp();
  const equipped = useEquipped()[def.slot]?.id === def.id;
  const owned = snap.owned.has(def.id);
  const shards = snap.player?.shards ?? 0;
  const why = (withShards: boolean) => !w ? "Connect a wallet" : !snap.registered ? "Register in Wallet first"
    : withShards ? (shards < rec.priceShards ? `Need ${rec.priceShards - shards} more shards` : "")
    : snap.mono < rec.priceMono ? `Need ${(rec.priceMono - snap.mono).toFixed(2)} more MONO` : "";
  const buy = (withShards: boolean) => {
    const reason = why(withShards);
    return (
      <div className="cs-buy">
        <button className={`gx-btn${withShards ? " ghost" : ""}`} disabled={busy || !!reason} data-buy={withShards ? "shards" : "mono"} title={reason || undefined}
          aria-label={withShards ? `Buy ${def.name} with shards` : `Buy ${def.name} with MONO`}
          onClick={() => run(`Buy ${def.name}`, () => buyCosmetic(w!, def.id, withShards))}>
          {withShards ? `${rec.priceShards} shards` : <><MonoIcon size={14} />&nbsp;{rec.priceMono} MONO</>}
        </button>
        {reason && <span className="cs-why">{reason}</span>}
      </div>
    );
  };
  return (
    <div className="cs-item" data-cosmetic={def.id} data-owned={owned} data-equipped={equipped}>
      <Preview def={def} snap={snap} />
      <div className="cs-body">
        <h3>{def.name} <span className="cs-slot">{def.slot === "frame" ? "Card frame" : "Name title"}</span></h3>
        <p>{def.text}</p>
        {owned ? (
          <div className="cs-buy">
            <span className="cs-owned">Owned</span>
            <button className="gx-btn ghost sm" onClick={() => setEquip(w!.publicKey.toBase58(), def.slot, equipped ? null : def.id)}>{equipped ? "Unequip" : "Equip"}</button>
          </div>
        ) : (
          <div className="cs-prices">{rec.priceMono > 0 && buy(false)}{rec.priceShards > 0 && buy(true)}</div>
        )}
      </div>
    </div>
  );
}

export default function ShopScreen() {
  const { w, snap } = useApp();
  if (!snap) return <div className="gx-empty">Loading…</div>;
  const items = snap.cosmetics.flatMap((rec) => { const def = defOf(rec.id); return def ? [{ rec, def }] : []; });
  return (
    <div className="gx mk">
      <section className="gx-panel panel">
        <div className="gx-head">
          <h2>Shop</h2><span className="rule" />
          {w && snap.registered && <span className="meta cs-bal">
            <span><MonoIcon size={14} /> <b className="num" data-mono>{snap.mono.toFixed(2)}</b> MONO</span>
            <span><b className="num" data-shards={snap.player?.shards ?? 0}>{snap.player?.shards ?? 0}</b> shards</span>
          </span>}
        </div>
        <div className="dim">MONO spent here is burned. Shards come from fusing duplicates in Collection. Ownership is on chain; what you wear is remembered in this browser, so other players see only their own choices.</div>
        {!w ? <NeedWallet /> : items.length ? <div className="cs-grid">{items.map(({ rec, def }) => <Item key={def.id} rec={rec} def={def} snap={snap} />)}</div>
          : <div className="gx-empty">Nothing for sale on this cluster.</div>}
      </section>
    </div>
  );
}
