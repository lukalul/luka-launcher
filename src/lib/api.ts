// Typed calls into the Rust side (src-tauri/src/lib.rs). Outside Tauri (a plain browser on the Vite dev server) the
// calls answer from `mock.ts`, so every screen can be looked at and screenshotted without a game install.
import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import { listen as tauriListen, type UnlistenFn } from "@tauri-apps/api/event";
import { mockInvoke, mockListen } from "./mock";

export interface AppInfo {
  version: string;
  root: string;
  totalMemoryMb: number;
  vulkanPresent: boolean;
  gpu: string;
  seenChangelog: string;
  javaLauncherPresent: boolean;
  offer1211: boolean;
  moved: boolean;
}

export interface SettingsView {
  ramMb: number;
  ramDefaultMb: number;
  totalMemoryMb: number;
  renderer: "normal" | "vulkan";
  version: string;
  javaArgs: string;
  javaArgsWarning: string;
  onLaunch: "keep" | "hide" | "close";
  discordStatus: boolean;
  nvOptimize: boolean;
  noHitDelay: boolean;
  frameDecoupling: boolean;
  oldOverlays: boolean;
  /** SubFrame, the replay mod, is installed */
  replays: boolean;
  nowPlaying: boolean;
  schematics: boolean;
  customMsApp: boolean;
  /** the branch the next Play uses, "" for the normal version */
  branch: string;
  /** the branches this account has */
  branches: { id: string; name: string; note: string; version: string }[];
  launcherDir: string;
  gameDir: string;
}

export interface Release {
  version: string;
  notes: string[];
  /** headings, each with how many of the notes belong to it; empty on older lists */
  sections: { title: string; count: number }[];
  /** the notes (by index) that have a picture */
  pictures: { note: number; alt: string }[];
}

export interface ManifestView {
  sequence: number;
  latest: string;
  launcherVersion: string;
  versions: string[];
  changelog: Release[];
  fromCache: boolean;
  launcherUpdate: string | null;
}

export interface Account {
  kind: "offline" | "msa";
  name: string;
  uuid: string;
  selected: boolean;
}

export interface Problem {
  title: string;
  help: string;
  vulkan: boolean;
}

export interface PlayResult {
  status: string;
  problem: Problem | null;
  after: string | null;
  crash: string | null;
  offerLogs: boolean;
  /** Vulkan could not start and Normal is saved now: start once more. */
  switched: boolean;
}

export interface Progress {
  status: string;
  fraction: number;
  phase: "idle" | "preparing" | "running";
}

/** A server from the chosen version's own server list. */
/** Another Minecraft folder on this PC and what luka can take from it. */
export interface OtherClient {
  name: string;
  path: string;
  used: number;
  options: number;
  servers: number;
  packs: number;
  /** How many of luka's mods its own settings say something about. */
  mods: number;
}

export interface SavedServer {
  name: string;
  address: string;
  /** Its picture as a data: URL. */
  icon: string | null;
}

export interface Recording {
  path: string;
  name: string;
  mc: string;
  bytes: number;
  modified: number;
  duration: number | null;
  kills: number | null;
  /** One picture from it as a data: URL, when the editor has made one. */
  picture: string | null;
}

export interface Built {
  files: string[];
  bytes: number;
}

export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return inTauri ? tauriInvoke<T>(cmd, args) : mockInvoke<T>(cmd, args);
}

export function listen<T>(event: string, handler: (payload: T) => void): Promise<UnlistenFn> {
  return inTauri ? tauriListen<T>(event, (e) => handler(e.payload)) : mockListen<T>(event, handler);
}

export const api = {
  appInfo: () => call<AppInfo>("app_info"),
  getSettings: () => call<SettingsView>("get_settings"),
  setSetting: (key: string, value: string) => call<SettingsView>("set_setting", { key, value }),
  javaArgsWarning: (text: string) => call<string>("java_args_warning", { text }),
  cachedManifest: () => call<ManifestView | null>("cached_manifest"),
  newsPicture: (version: string, note: number) => call<string>("news_picture", { version, note }),
  loadManifest: () => call<ManifestView>("load_manifest"),
  refreshIdekAccess: () => call<boolean>("refresh_idek_access"),
  refreshBranches: () => call<void>("refresh_branches"),
  chooseVersion: (id: string) => call<SettingsView>("choose_version", { id }),
  chooseRenderer: (value: string) => call<SettingsView>("choose_renderer", { value }),
  listAccounts: () => call<Account[]>("list_accounts"),
  accountSkin: (uuid: string) => call<string | null>("account_skin", { uuid }),
  selectAccount: (a: Account) => call<Account[]>("select_account", { kind: a.kind, uuid: a.uuid }),
  removeAccount: (a: Account) => call<Account[]>("remove_account", { kind: a.kind, uuid: a.uuid }),
  undoRemoveAccount: (a: Account) => call<Account[]>("undo_remove_account", { kind: a.kind, uuid: a.uuid }),
  addOffline: (name: string) => call<Account[]>("add_offline_account", { name }),
  microsoftSignIn: () => call<Account[]>("microsoft_sign_in"),
  cancelMicrosoftSignIn: () => call<void>("cancel_microsoft_sign_in"),
  play: (server: string | null) => call<PlayResult>("play", { server }),
  savedServers: () => call<SavedServer[]>("saved_servers"),
  otherClients: () => call<OtherClient[]>("other_clients"),
  bringOver: (path: string, what: { options: boolean; servers: boolean; packs: boolean; mods: boolean }) => call<{ options: number; servers: number; packs: number; mods: number }>("bring_over", { path, ...what }),
  recordings: () => call<Recording[]>("recordings"),
  repair: () => call<string>("repair"),
  logParts: () => call<[string, string][]>("log_parts"),
  previewLogs: (parts: string[]) => call<Built>("preview_logs", { parts }),
  sendLogs: (note: string, parts: string[], crash: boolean) => call<string>("send_logs", { note, parts, crash }),
  openEditor: (recording: string | null = null) => call<void>("open_editor", { recording }),
  openFolder: (which: "game" | "launcher") => call<void>("open_folder", { which }),
  openLink: (url: string) => call<void>("open_link", { url }),
  updateLauncher: () => call<string>("update_launcher"),
  devHooks: () => call<[string | null, string | null, string | null]>("dev_hooks"),
};

/** Rust errors arrive as plain strings (or a Problem for a refused renderer). */
export function message(e: unknown): string {
  if (typeof e === "string") return e;
  if (e && typeof e === "object" && "title" in e) return String((e as Problem).title);
  return e instanceof Error ? e.message : String(e);
}
