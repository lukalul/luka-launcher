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
  renderer: "normal",
  version: "1.8.9",
  javaArgs: "",
  javaArgsWarning: "",
  onLaunch: "keep",
  discordStatus: true,
  nvOptimize: true,
  noHitDelay: false,
  customMsApp: false,
  launcherDir: "C:\\Users\\Player\\AppData\\Local\\Luka\\luka",
  gameDir: "C:\\Users\\Player\\AppData\\Local\\Luka\\luka\\game",
};

let accounts = [
  { kind: "msa", name: "LukaLUL", uuid: "a1", selected: true },
  { kind: "offline", name: "TestPlayer", uuid: "b2", selected: false },
];
let removed: { account: (typeof accounts)[number]; index: number } | null = null;

const manifest = {
  sequence: 1796253280,
  latest: "1.9.4",
  launcherVersion: "1.9.2",
  versions: ["1.8.9", "1.7.10"],
  fromCache: false,
  launcherUpdate: null,
  changelog: [
    {
      version: "1.9.4",
      notes: [
        "The FPS box in replays shows the FPS you really had in game. Instant Replay clips topped out at about 4,000 FPS before; it now also counts the frames it leaves out.",
      ],
    },
    {
      version: "1.9.3",
      notes: ["Your own skin shows in replays again (third person, free camera and your first-person arm). Clips you already recorded are fixed too."],
    },
    {
      version: "1.9.2",
      notes: [
        "Sign text is now part of the world itself instead of being drawn sign by sign every frame. Big win in sign-heavy lobbies, most of all on 1.7.10.",
        "Text that stays the same (name tags, holograms, scoreboards, HUD) is kept ready on the GPU instead of being rebuilt every frame.",
        "Player heads no longer re-read their skin every frame: about 7 % more FPS in lobbies full of heads.",
      ],
    },
    {
      version: "1.9.1",
      notes: [
        "Clear messages when something on your PC stops the game. If your graphics card cannot run Vulkan, the launcher says so, names your card, and keeps you on Normal.",
        "New players on PCs with little memory get less RAM by default (half of the PC's memory, up to 3 GB).",
      ],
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
    return { status: "Game closed", problem: null, after: null, crash: null, offerLogs: false };
  })();
}

export async function mockInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  await wait(60);
  const a = args ?? {};
  const out: Record<string, () => unknown> = {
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
    choose_version: () => {
      settings.version = a.id as string;
      return { ...settings };
    },
    choose_renderer: () => {
      settings.renderer = a.value as string;
      return { ...settings };
    },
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
