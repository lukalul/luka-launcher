// Calls into the editor's Rust side. In a developer build the page can also run in an ordinary browser:
// `editor.html?dev=PORT/TOKEN` talks to a `luka --editor --headless` through its media server.
import { invoke } from "@tauri-apps/api/core";
import { listen as tauriListen } from "@tauri-apps/api/event";

export const inTauri = "__TAURI_INTERNALS__" in window;
const dev = new URLSearchParams(location.search).get("dev");
const base = dev ? `http://127.0.0.1:${dev}` : "";

export async function call<T = unknown>(name: string, args: Record<string, unknown> = {}): Promise<T> {
  if (inTauri) return invoke<T>("editor_call", { name, args });
  const r = await fetch(`${base}/call/${name}`, { method: "POST", body: JSON.stringify(args) });
  const v = await r.json();
  if (v.error !== undefined) throw v.error;
  return v.ok as T;
}

const handlers = new Map<string, ((v: never) => void)[]>();
let polling = false;

export function listen<T>(event: string, f: (v: T) => void) {
  if (inTauri) {
    void tauriListen<T>(event, (e) => f(e.payload));
    return;
  }
  handlers.set(event, [...(handlers.get(event) ?? []), f as (v: never) => void]);
  if (!polling && base) {
    polling = true;
    void (async () => {
      let next = 0;
      for (;;) {
        try {
          const v = await (await fetch(`${base}/events/${next}`)).json();
          next = v.next;
          for (const [name, value] of v.events) handlers.get(name)?.forEach((h) => h(value as never));
        } catch {
          await new Promise((r) => setTimeout(r, 1000));
        }
      }
    })();
  }
}

/** The system's own open and save windows; in a plain browser (tests) the answer comes from `window.testPick`. */
export const pick = (kind: "open" | "save" | "folder" | "skin", name = "", folder = ""): Promise<string[]> =>
  inTauri ? invoke("editor_pick", { kind, name, folder }) : Promise.resolve((window as { testPick?: string[] }).testPick ?? []);

export const reveal = (path: string, play = false): Promise<void> => (inTauri ? invoke("editor_reveal", { path, play }) : Promise.resolve());

export const message = (e: unknown) => (typeof e === "string" ? e : e instanceof Error ? e.message : String(e));
