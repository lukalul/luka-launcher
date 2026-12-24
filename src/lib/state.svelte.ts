// The window's shared state, kept in one place so every screen reads the same settings, accounts and progress.
import { api, listen, message, type Account, type AppInfo, type ManifestView, type Problem, type Progress, type SettingsView } from "./api";
import { notify } from "./notify.svelte";

export type Page = "home" | "recordings" | "news" | "settings" | "accounts";
const PAGES: string[] = ["home", "recordings", "news", "settings", "accounts"];

export interface DialogState {
  kind: "logs" | "signin" | "bring";
  crash?: boolean;
}

/** What a Minecraft offline name allows (3 to 16 letters, digits or _), checked as the player types. */
export function checkOfflineName(raw: string, accounts: Account[], tried: boolean): { text: string; tone: "hint" | "error"; ok: boolean; existing: Account | null } {
  const name = raw.trim();
  const bad = [...name].find((c) => !/[A-Za-z0-9_]/.test(c));
  if (bad) return { text: `${bad === " " ? "No spaces" : `No "${bad}"`}: only letters, numbers and _`, tone: "error", ok: false, existing: null };
  if (name.length > 16) return { text: `16 characters at most (this one has ${name.length})`, tone: "error", ok: false, existing: null };
  if (name.length < 3) {
    return tried && name.length > 0
      ? { text: "At least 3 characters", tone: "error", ok: false, existing: null }
      : { text: "3 to 16 letters, numbers or _", tone: "hint", ok: false, existing: null };
  }
  const existing = accounts.find((a) => a.kind === "offline" && a.name.toLowerCase() === name.toLowerCase()) ?? null;
  if (existing) return { text: existing.selected ? "Already your active account" : "Already in your list: Enter switches to it", tone: "hint", ok: !existing.selected, existing };
  return { text: "Press Enter to add it", tone: "hint", ok: true, existing: null };
}

const MAX_LOG_LINES = 4000;

class AppStore {
  page = $state<Page>("home");
  info = $state<AppInfo | null>(null);
  settings = $state<SettingsView | null>(null);
  manifest = $state<ManifestView | null>(null);
  manifestState = $state<"loading" | "ok" | "offline" | "error">("loading");
  manifestError = $state("");
  accounts = $state<Account[]>([]);
  progress = $state<Progress>({ status: "", fraction: 0, phase: "idle" });
  /** What the progress belongs to, for the Play button's label. */
  task = $state<"play" | "repair" | null>(null);
  /** The last game run crashed: Home offers Send logs next to the log. */
  lastCrash = $state(false);
  log = $state<string[]>([]);
  showLog = $state(false);
  dialog = $state<DialogState | null>(null);
  switcherOpen = $state(false);
  /** Counts up when the launcher itself changed the server list. */
  serversChanged = $state(0);
  /** Test switch LUKA_NEXT_DEMO=offline:<text>: the Accounts name field starts with this text. */
  demoOfflineText = $state<string | null>(null);
  /** Test switch LUKA_NEXT_DEMO=about: Settings opens scrolled to the end. */
  demoScrollEnd = $state(false);
  busy = $derived(this.progress.phase !== "idle");
  selected = $derived(this.accounts.find((a) => a.selected) ?? null);
  unseenNews = $derived(!!this.manifest && !!this.info && this.manifest.latest !== "" && this.manifest.latest !== this.info.seenChangelog);

  async start() {
    const fromHash = location.hash.replace("#", "") as Page;
    if (PAGES.includes(fromHash)) this.page = fromHash;
    await Promise.all([
      api.appInfo().then((i) => (this.info = i)),
      api.getSettings().then((s) => (this.settings = s)),
      api
        .listAccounts()
        .then((a) => (this.accounts = a))
        .catch((e) => notify({ kind: "error", title: "Could not read your accounts", detail: message(e) })),
      api.cachedManifest().then((m) => m && (this.manifest = m)),
    ]);
    listen<Progress>("progress", (p) => (this.progress = p));
    listen<string[]>("game-log", (lines) => this.appendLog(lines));
    listen<{ problem: Problem; after: string | null }>("notice", (n) => {
      this.problem(n.problem, n.after, "warning");
      // a notice usually means luka changed a setting for this Play (Vulkan -> Normal): show the real choice
      api.getSettings().then((s) => (this.settings = s));
    });
    listen("vulkan-default", () =>
      notify({ kind: "info", title: "luka now uses Vulkan", detail: "More FPS on most PCs. To go back, pick Normal under Renderer.", duration: 12000 }),
    );
    if (this.info?.moved)
      notify({ kind: "success", title: "Welcome to the new luka launcher", detail: "Your accounts, settings and game files came along. Nothing else to do.", duration: 10000 });
    this.refreshManifest().then(() => this.refreshVersions());
    const [page, action, demo] = await api.devHooks().catch(() => [null, null, null]);
    if (page && PAGES.includes(page)) this.page = page as Page;
    if (action === "play" || action === "dryrun") setTimeout(() => this.play(), 1500);
    if (action === "repair") setTimeout(() => this.repair(), 1500);
    if (action === "signin") setTimeout(() => this.signInMicrosoft(), 1500);
    if (demo) this.demo(demo);
  }

  async refreshManifest(byPlayer = false) {
    this.manifestState = "loading";
    const retry = { label: "Retry", run: () => this.refreshManifest(true) };
    try {
      this.manifest = await api.loadManifest();
      this.manifestState = this.manifest.fromCache ? "offline" : "ok";
      if (this.manifest.fromCache) notify({ kind: "warning", title: "Could not reach luka's server", detail: "Using the update list saved in the last day.", action: retry });
      else if (byPlayer) notify({ kind: "success", title: "Update list loaded" });
      if (this.manifest.launcherUpdate && !this.busy) this.updateLauncher(this.manifest.launcherUpdate);
    } catch (e) {
      this.manifestError = message(e);
      this.manifestState = this.manifest ? "offline" : "error";
      notify({ kind: this.manifest ? "warning" : "error", title: "Could not reach luka's server", detail: this.manifestError, action: retry });
    }
  }

  /** Launcher updates are not optional (as in the Java launcher): the installer runs and opens the new version. */
  async updateLauncher(version: string) {
    notify({ kind: "info", title: `Updating the launcher to ${version}`, detail: "It opens again in a few seconds." });
    try {
      await api.updateLauncher();
    } catch (e) {
      notify({ kind: "warning", title: "Could not update the launcher", detail: message(e) });
    }
  }

  appendLog(lines: string[]) {
    const next = this.log.concat(lines);
    this.log = next.length > MAX_LOG_LINES ? next.slice(next.length - MAX_LOG_LINES) : next;
  }

  go(page: Page) {
    this.page = page;
    this.switcherOpen = false;
    if (page === "news" && this.manifest?.latest && this.info) {
      const latest = this.manifest.latest;
      api.setSetting("seenChangelog", latest).then(() => this.info && (this.info.seenChangelog = latest));
    }
  }

  openLog() {
    this.go("home");
    this.showLog = true;
  }

  /** A plain-words problem from the Rust side (Diagnosis) as a notification; the log has the details. */
  problem(p: Problem, after: string | null | undefined, kind: "warning" | "error") {
    notify({ kind, title: p.title, detail: [after, p.help].filter(Boolean).join(" "), action: { label: "Show log", run: () => this.openLog() } });
  }

  // ---- accounts ----

  /** idek and the branches are offered per account: the choices follow the chosen account. */
  async refreshVersions() {
    await Promise.all([api.refreshIdekAccess().catch(() => false), api.refreshBranches().catch(() => {})]);
    const m = await api.cachedManifest().catch(() => null);
    if (m && this.manifest) this.manifest = { ...this.manifest, versions: m.versions };
    this.settings = await api.getSettings().catch(() => this.settings);
  }

  async selectAccount(a: Account) {
    if (a.selected) return;
    try {
      this.accounts = await api.selectAccount(a);
      await this.refreshVersions();
    } catch (e) {
      notify({ kind: "error", title: "Could not switch accounts", detail: message(e) });
    }
  }

  async removeAccount(a: Account) {
    try {
      this.accounts = await api.removeAccount(a);
      notify({
        kind: "info",
        title: `Removed ${a.name}`,
        detail: a.kind === "msa" ? "Its saved Microsoft login was deleted from this PC." : undefined,
        duration: 6000,
        action: { label: "Undo", run: () => this.undoRemove(a) },
      });
    } catch (e) {
      notify({ kind: "error", title: `Could not remove ${a.name}`, detail: message(e) });
    }
  }

  async undoRemove(a: Account) {
    try {
      this.accounts = await api.undoRemoveAccount(a);
    } catch (e) {
      notify({ kind: "error", title: `Could not bring back ${a.name}`, detail: message(e) });
    }
  }

  /** Adds (or switches to) an offline account and makes it active. Returns false when the name was refused. */
  async addOffline(raw: string): Promise<boolean> {
    const check = checkOfflineName(raw, this.accounts, true);
    if (check.existing?.selected) return true;
    if (!check.ok && !check.existing) return false;
    try {
      this.accounts = await api.addOffline(raw.trim());
      await this.refreshVersions();
      if (check.existing) notify({ kind: "info", title: `Switched to ${check.existing.name}` });
      else notify({ kind: "success", title: `Added ${raw.trim()}`, detail: "Offline account, ready to play." });
      return true;
    } catch (e) {
      notify({ kind: "error", title: "Could not add the account", detail: message(e) });
      return false;
    }
  }

  signInMicrosoft() {
    this.switcherOpen = false;
    this.dialog = { kind: "signin" };
  }

  // ---- play and repair ----

  /** Starts the game; with an address it joins that server as soon as it is up. */
  async play(server: string | null = null) {
    if (this.busy) return;
    if (!this.selected) {
      this.go("accounts");
      notify({ kind: "info", title: "Add an account to play", detail: "Type a name for an offline account, or sign in with Microsoft." });
      return;
    }
    this.log = [];
    this.lastCrash = false;
    this.task = "play";
    this.progress = { status: "Checking for updates", fraction: 0.005, phase: "preparing" };
    const showLog = { label: "Show log", run: () => this.openLog() };
    let again = false;
    try {
      const r = await api.play(server);
      again = r.switched;
      this.lastCrash = r.offerLogs;
      if (r.problem) {
        this.problem(r.problem, r.after, r.offerLogs ? "error" : "warning");
      } else if (r.offerLogs && r.crash?.startsWith("exit code")) {
        // no crash report, just a non-zero exit (closed from outside, killed, or a crash Java could not write down)
        notify({ kind: "warning", title: "The game stopped unexpectedly", detail: `It closed with ${r.crash}. If that was not you, sending the logs helps luka's team find out why.`, action: showLog });
      } else if (r.offerLogs) {
        const found = r.crash?.startsWith("crash report ") ? `a crash report (${r.crash.slice(13)})` : `a Java crash file (${r.crash?.replace("Java crashed, ", "")})`;
        notify({ kind: "error", title: "The game crashed", detail: `luka found ${found}. Sending the logs helps luka's team find out why.`, action: showLog });
      } else if (r.status.startsWith("Dry run")) {
        notify({ kind: "info", title: "Dry run finished", detail: "The game's command line is in launcher.log." });
      } else if (r.status !== "Game closed") {
        notify({ kind: "warning", title: "The game stopped unexpectedly", detail: r.status, action: showLog });
      }
    } catch (e) {
      notify({ kind: "error", title: "luka could not start the game", detail: message(e), action: showLog });
    } finally {
      this.task = null;
      this.settings = await api.getSettings();
      this.accounts = await api.listAccounts().catch(() => this.accounts);
      await this.refreshVersions();
    }
    if (again) await this.play(server);
  }

  async repair() {
    if (this.busy) return;
    this.log = [];
    this.task = "repair";
    this.progress = { status: "Checking for updates", fraction: 0.005, phase: "preparing" };
    try {
      const done = await api.repair();
      notify({ kind: "success", title: "Game files repaired", detail: done });
    } catch (e) {
      notify({ kind: "error", title: "Repair did not finish", detail: message(e), action: { label: "Retry", run: () => this.repair() } });
    } finally {
      this.task = null;
    }
  }

  // ---- test switch LUKA_NEXT_DEMO (screenshots; never set for players) ----

  private demo(what: string) {
    const [kind, arg = ""] = what.split(/:(.*)/s);
    const later = (ms: number, f: () => void) => setTimeout(f, ms);
    if (kind === "toasts") {
      this.go("home");
      const keep = { duration: 0 };
      later(400, () => notify({ ...keep, kind: "success", title: "Game files repaired", detail: "Minecraft 1.8.9 and luka's files are repaired." }));
      later(700, () => notify({ ...keep, kind: "info", title: "Removed TestPlayer", action: { label: "Undo", run: () => {} } }));
      later(1000, () =>
        notify({ ...keep, kind: "warning", title: "Could not reach luka's server", detail: "Using the update list saved in the last day.", action: { label: "Retry", run: () => {} } }),
      );
      later(1300, () =>
        notify({
          ...keep,
          kind: "error",
          title: "The game crashed",
          detail: "luka found a crash report (crash-2026-12-03_14.02.11-client.txt). Sending the logs helps luka's team find out why.",
          action: { label: "Show log", run: () => this.openLog() },
        }),
      );
    } else if (kind === "error") {
      this.go("home");
      later(400, () =>
        this.problem(
          {
            title: "Windows blocked luka's Vulkan renderer",
            help: "Smart App Control (or a policy set by your school or work) only lets signed files run, and the Vulkan renderer's file is not signed yet. The Normal renderer plays the same and is not blocked.",
            vulkan: true,
          },
          null,
          "error",
        ),
      );
    } else if (kind === "offline") {
      this.go("accounts");
      this.demoOfflineText = arg;
    } else if (kind === "add") {
      this.go("accounts");
      later(400, () => this.addOffline(arg));
    } else if (kind === "about") {
      this.go("settings");
      this.demoScrollEnd = true;
    } else if (kind === "switcher") {
      later(300, () => (this.switcherOpen = true));
    }
  }
}

export const app = new AppStore();
