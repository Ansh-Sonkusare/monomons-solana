import { createRoot } from "react-dom/client";
import App from "./App";
import { WalletRoot } from "./wallet";
import "./style.css";

if (import.meta.env.DEV) await import("./devwallet").then((m) => m.registerDevWallet());
createRoot(document.getElementById("root")!).render(<WalletRoot><App /></WalletRoot>);
