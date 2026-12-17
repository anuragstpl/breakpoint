import { mount } from "svelte";
import "../lib/theme.css";
import App from "./Overlay.svelte";

export default mount(App, { target: document.getElementById("app")! });
