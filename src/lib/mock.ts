// Stand-in answers for a plain browser (design work and screenshots without Tauri). Nothing here touches files or the
// network. `?state=preparing|running|signin|problem` in the address starts a screen in that state.
type Handler = (payload: unknown) => void;
const handlers = new Map<string, Set<Handler>>();

function emit(event: string, payload: unknown) {
  handlers.get(event)?.forEach((h) => h(payload));
}

export function mockListen<T>(event: string, handler: (payload: T) => void): Promise<() => void> {
  if (!handlers.has(event)) handlers.set(event, new Set());
  handlers.get(event)!.add(handler as Handler);
  return Promise.resolve(() => handlers.get(event)?.delete(handler as Handler));
}

const settings = {
  ramMb: 3072,
  ramDefaultMb: 3072,
  totalMemoryMb: 16304,
  renderer: "vulkan",
  version: "1.8.9",
  javaArgs: "",
  javaArgsWarning: "",
  onLaunch: "keep",
  discordStatus: true,
  nvOptimize: true,
  noHitDelay: false,
  frameDecoupling: true,
  oldOverlays: false,
  replays: true,
  nowPlaying: true,
  schematics: true,
  customMsApp: false,
  branch: "",
  branches: typeof localStorage !== "undefined" && localStorage.getItem("branches") ? [{ id: "experimental", name: "Experimental", note: "New things first, may break", version: "4.2.0-x1" }, { id: "private", name: "Private", note: "", version: "4.1.2-p3" }] : [],
  launcherDir: "C:\\Users\\Player\\AppData\\Local\\Luka\\luka",
  gameDir: "C:\\Users\\Player\\AppData\\Local\\Luka\\luka\\game",
};

let accounts = [
  { kind: "msa", name: "LukaLUL", uuid: "a1", selected: true },
  { kind: "offline", name: "TestPlayer", uuid: "b2", selected: false },
];
let removed: { account: (typeof accounts)[number]; index: number } | null = null;

const scenes = [0, 1, 2].map((n) => new URL(`../assets/scene-${n}.webp`, import.meta.url).href);

const manifest = {
  sequence: 1796253280,
  latest: "4.0.0",
  launcherVersion: "1.9.2",
  versions: ["1.8.9", "1.7.10"],
  fromCache: false,
  launcherUpdate: null,
  changelog: [
    {
      version: "4.0.0",
      notes: [
        "Pack Maker: build your own texture pack from the packs you have. The sword from one, the hearts from another, wool from a third.",
        "Kill Effects: fireworks, lightning, flames and more, with a sound, where a player you killed stood.",
        "Replay studio: change names, skins, time of day and weather for each clip.",
        "Crosshair: draw your own on a grid, starting from any shape.",
        "A damaged settings file no longer stops the game from starting.",
      ],
      sections: [
        { title: "Highlights", count: 3 },
        { title: "New", count: 1 },
        { title: "Fixed", count: 1 },
      ],
      pictures: [
        { note: 0, alt: "Pack Maker with sword looks from many packs" },
        { note: 1, alt: "A firework where a player was killed" },
        { note: 2, alt: "The replay studio with a clip on the timeline" },
      ],
    },
    {
      version: "3.4.2",
      notes: ["Replays: a shop window closed right after a purchase no longer stays on the screen for the rest of the replay."],
      sections: [],
      pictures: [],
    },
  ],
};

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

function mockPlay() {
  const steps: [string, number][] = [
    ["Checking for updates", 0.02],
    ["Checking mods 9/19", 0.8],
    ["Downloading assets 120/312", 0.4],
    ["Starting luka", 0.95],
  ];
  return (async () => {
    for (const [status, fraction] of steps) {
      emit("progress", { status, fraction, phase: "preparing" });
      emit("game-log", [`[launcher] ${status}`]);
      await wait(700);
    }
    emit("progress", { status: "Playing", fraction: 1, phase: "running" });
    emit("game-log", ["[12:00:01] [Render thread/INFO]: Setting user: TestPlayer", "[12:00:02] [Render thread/INFO]: LWJGL Version: 2.9.4"]);
    await wait(3000);
    emit("progress", { status: "", fraction: 0, phase: "idle" });
    return { status: "Game closed", problem: null, after: null, crash: null, offerLogs: false, switched: false };
  })();
}

export async function mockInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  await wait(60);
  const a = args ?? {};
  const out: Record<string, () => unknown> = {
    news_picture: () => scenes[Number(a.note) % scenes.length],
    app_info: () => ({
      version: "0.1.0",
      root: settings.launcherDir,
      totalMemoryMb: 16304,
      vulkanPresent: true,
      gpu: "NVIDIA GeForce RTX 3070",
      seenChangelog: "1.9.3",
      javaLauncherPresent: true,
      offer1211: false,
      moved: false,
    }),
    get_settings: () => ({ ...settings }),
    set_setting: () => {
      (settings as Record<string, unknown>)[a.key as string] =
        a.key === "ramMb" ? Number(a.value) : a.value === "true" ? true : a.value === "false" ? false : a.value;
      return { ...settings };
    },
    java_args_warning: () => ((a.text as string).includes("-Xmx") ? "Ignored: -Xmx4G: memory is set with the RAM slider." : ""),
    cached_manifest: () => ({ ...manifest, fromCache: true }),
    load_manifest: () => manifest,
    refresh_idek_access: () => false,
    refresh_branches: () => undefined,
    choose_version: () => {
      settings.version = a.id as string;
      return { ...settings };
    },
    choose_renderer: () => {
      settings.renderer = a.value as string;
      return { ...settings };
    },
    account_skin: () => localStorage.getItem("skin"),
    saved_servers: () => localStorage.getItem("noservers") ? [] : [
      { name: "Hypixel", address: "mc.hypixel.net", icon: null },
      { name: "CompMC", address: "compmc.net", icon: null },
      { name: "Viper", address: "viper.example", icon: null },
      { name: "A friend's very long server name", address: "play.example.org", icon: null },
    ],
    other_clients: () => [
      { name: "Lunar Client", path: "C:/Users/you/.lunarclient/game", used: Date.now() - 864e5, options: 41, servers: 9, packs: 0, mods: 0 },
      { name: "Prism: 1.8.9 (AxolotlClient)", path: "C:/Users/you/AppData/Roaming/PrismLauncher/instances/1.8.9/.minecraft", used: Date.now() - 3 * 864e5, options: 40, servers: 6, packs: 4, mods: 21 },
      { name: "OneClient: 1.8.9 Forge", path: "C:/Users/you/AppData/Roaming/Polyfrost/OneClient/clusters/1.8.9 Forge", used: Date.now() - 4 * 864e5, options: 39, servers: 3, packs: 2, mods: 0 },
      { name: "Minecraft and Badlion", path: "C:/Users/you/AppData/Roaming/.minecraft", used: Date.now() - 6 * 864e5, options: 38, servers: 14, packs: 23, mods: 0 },
      { name: "CurseForge: All the Mods 10", path: "C:/Users/you/curseforge/minecraft/Instances/All the Mods 10", used: Date.now() - 200 * 864e5, options: 30, servers: 1, packs: 0, mods: 0 },
    ],
    bring_over: async () => {
      await new Promise((r) => setTimeout(r, 900));
      return { options: 38, servers: 11, packs: 23, mods: a.mods ? 21 : 0 };
    },
    recordings: () =>
      Array.from({ length: 9 }, (_, i) => ({ path: `r${i}`, name: i % 2 ? `rec-2026122${i % 3}-14552${i}` : `clip-2026122${i % 3}-02361${i}`, mc: i % 3 ? "1.8.9" : "1.7.10", bytes: 42e5 * (i + 1), modified: Date.now() - i * 5e7, duration: 30 + i * 17, kills: i % 4, picture: null })),
    list_accounts: () => accounts,
    select_account: () => {
      accounts = accounts.map((x) => ({ ...x, selected: x.uuid === a.uuid }));
      return accounts;
    },
    remove_account: () => {
      const i = accounts.findIndex((x) => x.uuid === a.uuid);
      const wasSelected = accounts[i]?.selected;
      removed = i >= 0 ? { account: accounts[i], index: i } : null;
      accounts = accounts.filter((x) => x.uuid !== a.uuid);
      if (wasSelected && accounts.length) accounts = accounts.map((x, j) => ({ ...x, selected: j === 0 }));
      return accounts;
    },
    undo_remove_account: () => {
      if (!removed || removed.account.uuid !== a.uuid) throw "That account can no longer be restored";
      const r = removed;
      removed = null;
      if (r.account.selected) accounts = accounts.map((x) => ({ ...x, selected: false }));
      accounts.splice(Math.min(r.index, accounts.length), 0, r.account);
      return accounts;
    },
    add_offline_account: () => {
      const name = String(a.name);
      const existing = accounts.find((x) => x.kind === "offline" && x.name.toLowerCase() === name.toLowerCase());
      accounts = accounts.map((x) => ({ ...x, selected: x === existing }));
      if (!existing) accounts.push({ kind: "offline", name, uuid: `offline-${name}`, selected: true });
      return accounts;
    },
    cancel_microsoft_sign_in: () => undefined,
    log_parts: () => [
      ["game_log", "Game log (last 3 sessions, without chat)"],
      ["crashes", "Crash reports (last week)"],
      ["profiler", "FPS Profiler results"],
      ["renders", "Replay render logs"],
      ["launcher_log", "Launcher log"],
      ["settings", "Video and replay settings"],
      ["system", "System and mod list (OS, CPU and GPU names, memory, mod files)"],
    ],
    preview_logs: () => ({ files: ["game/latest.log", "launcher/launcher.log", "report.json"], bytes: 48213 }),
    open_folder: () => undefined,
    open_editor: () => undefined,
    open_link: () => undefined,
    dev_hooks: () => [null, null, new URLSearchParams(location.search).get("demo")],
  };
  if (cmd === "play") return (await mockPlay()) as T;
  if (cmd === "microsoft_sign_in") {
    emit("ms-code", { code: "F7KQ-2LMB", url: "https://www.microsoft.com/link" });
    return new Promise<T>(() => {});
  }
  if (cmd === "repair" || cmd === "send_logs") throw "Not available in the browser preview";
  if (!(cmd in out)) throw `Unknown command ${cmd}`;
  return out[cmd]() as T;
}
