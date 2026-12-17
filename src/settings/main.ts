import { mount } from "svelte";
import "../lib/theme.css";
import App from "./Settings.svelte";

// Show what went wrong instead of a blank window.
function showError(what: unknown) {
  const text = what instanceof Error ? `${what.message}\n\n${what.stack ?? ""}` : String(what);
  let box = document.getElementById("fatal");
  if (!box) {
    box = document.createElement("pre");
    box.id = "fatal";
    box.style.cssText =
      "position:fixed;inset:16px;z-index:99999;margin:0;padding:16px;overflow:auto;white-space:pre-wrap;" +
      "font:12px/1.5 ui-monospace,Consolas,monospace;background:#1b1b22;color:#ff8a8a;border-radius:12px;";
    document.body.appendChild(box);
  }
  box.textContent = `Breakpoint Settings hit an error:\n\n${text}`;
}
window.addEventListener("error", (e) => showError(e.error ?? e.message));
window.addEventListener("unhandledrejection", (e) => showError(e.reason));

let app;
try {
  app = mount(App, { target: document.getElementById("app")! });
} catch (e) {
  showError(e);
}
export default app;
