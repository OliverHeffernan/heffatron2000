import { createRoot } from "react-dom/client";
import { App } from "./components/app/App";
import { ConfigProvider } from "./components/ConfigProvider";
import "./styles.css";

createRoot(document.getElementById("root")!).render(
  <ConfigProvider>
    <App />
  </ConfigProvider>,
);
