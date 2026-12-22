import "../app.css";
import { mount } from "svelte";
import Editor from "./Editor.svelte";
import { ed } from "./lib/store.svelte";
import { player } from "./lib/player";
import { buildPlan } from "./lib/plan";
import { call } from "./lib/bridge";

// for tests from the console of a developer build
if (import.meta.env.DEV) Object.assign(window, { ed, player, buildPlan, call });

export default mount(Editor, { target: document.getElementById("app")! });
