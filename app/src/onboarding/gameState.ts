import { useApp } from "../App";

/** What onboarding reads from the app. Wallet and username work plug in by changing this one hook. */
export type GameState = {
  isConnected: boolean;
  isRegistered: boolean;
  sol: number;
  usdc: number;
  mono: number;
  /** Heroes the wallet owns, loaners included. */
  heroCount: number;
  /** null when this build has no username feature, so the step is skipped. */
  hasName: boolean | null;
  hasSummoned: boolean;
  hasWonPve: boolean;
  /** In a live PvE fight or 3v3 match. The guide stays out of the way of the stage. */
  inBattle: boolean;
};

export function useGameState(): GameState {
  const { w, snap } = useApp();
  const me = w?.publicKey;
  const pity = snap?.banners.some((b) => b.pending !== null || (b.pity !== null && (b.pity.sinceFive > 0 || b.pity.sinceFour > 0))) ?? false;
  return {
    isConnected: !!w,
    isRegistered: !!snap?.registered,
    sol: snap?.sol ?? 0,
    usdc: snap?.usdc ?? 0,
    mono: snap?.mono ?? 0,
    heroCount: snap?.mine.length ?? 0,
    hasName: snap && "username" in snap ? typeof snap.username === "string" && snap.username.length > 0 : null,
    hasSummoned: pity || (snap?.mine.some((c) => !c.loaner) ?? false),
    hasWonPve: (snap?.player?.pveWon ?? 0) > 0 || (!!me && !!snap?.battles.some((b) => b.mode === "pve" && b.status === "finished" && b.challenger.equals(me))),
    inBattle: !!me && !!snap && (snap.battles.some((b) => b.status !== "finished" && (b.challenger.equals(me) || b.opponent.equals(me)))
      || snap.matches.some((a) => a.phase !== "open" && a.phase !== "finished" && a.players.some((p) => p.equals(me)))),
  };
}
