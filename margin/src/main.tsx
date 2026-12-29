import "@fontsource-variable/inter";
import "@fontsource-variable/jetbrains-mono";
import { createRoot } from "react-dom/client";
import { App } from "./components/app/App";
import { ErrorBoundary } from "./components/app/ErrorBoundary";
import { ConfigProvider } from "./components/ConfigProvider";
import { PairGate } from "./components/app/PairDevice";
import { mobile } from "./lib/api";
import { followViewport } from "./lib/viewport";
import "./styles.css";

if (mobile) followViewport();

createRoot(document.getElementById("root")!).render(
  <ErrorBoundary>
    <ConfigProvider>
      <PairGate>
        <App />
      </PairGate>
    </ConfigProvider>
  </ErrorBoundary>,
);
