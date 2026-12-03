import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../design/tokens.css";
import "./stage.css";
import { Stage } from "./Stage";

const root = document.getElementById("root");
if (root === null) {
  throw new Error("stage.html is missing the #root element");
}

createRoot(root).render(
  <StrictMode>
    <Stage />
  </StrictMode>,
);
