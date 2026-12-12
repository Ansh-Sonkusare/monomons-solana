import type { GameState } from "./gameState";
import type { ScreenName } from "./content";

export type Step = {
  id: "wallet" | "funds" | "register" | "name" | "summon" | "fight";
  title: string;
  done: boolean;
  /** What to do next, shown only on the current step. */
  help: string;
  go: ScreenName | null;
};

/** The first-steps list. Each `done` is read from chain state, never from a click. */
export function stepsFor(g: GameState): Step[] {
  const funded = g.hasSummoned || g.mono >= 10 || (g.sol >= 0.05 && g.usdc >= 1);
  const steps: Step[] = [
    { id: "wallet", title: "Connect a wallet", done: g.isConnected, go: null,
      help: "Use Phantom, or play instantly with a burner wallet that lives in this browser." },
    { id: "funds", title: "Get devnet SOL and test USDC", done: g.isConnected && funded, go: "Wallet",
      help: "SOL pays fees and test USDC buys MONO. Both are free. In Wallet, press Airdrop for SOL, then get test USDC." },
    { id: "register", title: "Register for three free loaner heroes", done: g.isRegistered, go: "Wallet",
      help: "Registering is free. It creates your player record and lends you three heroes that can fight right away." },
    { id: "name", title: "Claim your name", done: g.hasName === true, go: "Wallet",
      help: "Pick a name for the ladder, matches and the market." },
    { id: "summon", title: "Buy MONO and make your first summon", done: g.hasSummoned, go: g.mono >= 10 ? "Summon" : "Wallet",
      help: g.mono >= 10 ? "You have MONO. Press Summon x1 on the main banner, then reveal your hero." : "Buy MONO in the Wallet shop. One summon costs 10 MONO." },
    { id: "fight", title: "Win your first PvE fight", done: g.hasWonPve, go: "Arena",
      help: "Pick a loaner in Arena and beat an Enemy. A win pays Stardust." },
  ];
  return steps.filter((s) => s.id !== "name" || g.hasName !== null);
}
