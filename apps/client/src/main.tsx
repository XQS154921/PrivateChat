import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";

// Use the visible area, in CSS pixels, when the IME overlays Android's layout viewport.
// The OS already accounts for pixel density and font scaling. Preserve pinch zoom.
function fitViewport() {
  const viewport = window.visualViewport;
  if (viewport && viewport.scale !== 1) return;
  const root = document.documentElement;
  const h = Math.min(window.innerHeight, viewport?.height ?? window.innerHeight);
  root.style.setProperty("--visible-height", h + "px");
  root.style.setProperty("--visible-top", (viewport?.offsetTop ?? 0) + "px");
  root.classList.toggle("short-screen", h < 420);
}
fitViewport();
window.addEventListener("resize", fitViewport);
window.visualViewport?.addEventListener("resize", fitViewport);
window.visualViewport?.addEventListener("scroll", fitViewport);

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode><App /></React.StrictMode>,
);
