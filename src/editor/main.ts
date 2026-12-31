import "../app.css";
import "./editor.css";
import { mount } from "svelte";
import Editor from "./Editor.svelte";
import { ed } from "./lib/store.svelte";
import { player } from "./lib/player";
import { buildPlan } from "./lib/plan";
import { call } from "./lib/bridge";

// for tests from the console: a developer build, or one built with VITE_HANDLES=1
if (import.meta.env.DEV || import.meta.env.VITE_HANDLES) Object.assign(window, { ed, player, buildPlan, call });

export default mount(Editor, { target: document.getElementById("app")! });
