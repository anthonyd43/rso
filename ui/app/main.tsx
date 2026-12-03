import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../design/tokens.css";
import { App } from "./App";

const root = document.getElementById("root");
if (root === null) {
  throw new Error("index.html is missing the #root element");
}

createRoot(root).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
