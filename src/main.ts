import { mount } from "svelte";
import "./app.css";
import App from "./App.svelte";
import { theme } from "./lib/theme";

// Apply the stored theme before the first paint to avoid a flash of the default one.
theme.init();

const app = mount(App, { target: document.getElementById("app")! });

export default app;
