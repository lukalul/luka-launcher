// Notifications: one small API for every message the launcher shows outside a form.
//
//   notify({ kind: "error", title: "The game crashed", detail: "...", action: { label: "Show log", run } })
//
// Info and success close by themselves after 4 s (warnings after 6 s), errors stay until dismissed. Hovering the stack
// pauses the timers. At most four are shown; a fifth pushes out the oldest (errors last). The same title and detail again refreshes
// the one already shown instead of stacking a copy.

export type NoticeKind = "info" | "success" | "warning" | "error";

export interface NoticeAction {
  label: string;
  run: () => void;
}

export interface NoticeInput {
  kind?: NoticeKind;
  title: string;
  detail?: string;
  action?: NoticeAction;
  /** Milliseconds before it closes by itself; 0 keeps it until dismissed. Defaults by kind. */
  duration?: number;
}

export interface Notice {
  id: number;
  kind: NoticeKind;
  title: string;
  detail: string;
  action: NoticeAction | null;
  duration: number;
}

const MAX_VISIBLE = 4;
const DEFAULT_MS: Record<NoticeKind, number> = { info: 4000, success: 4000, warning: 6000, error: 0 };

class Notifier {
  items = $state<Notice[]>([]);

  private nextId = 1;
  private paused = false;
  private timers = new Map<number, { handle: ReturnType<typeof setTimeout> | undefined; left: number; since: number }>();

  push(input: NoticeInput): number {
    const kind = input.kind ?? "info";
    const detail = input.detail?.trim() ?? "";
    const duration = input.duration ?? DEFAULT_MS[kind];
    const same = this.items.find((n) => n.kind === kind && n.title === input.title && n.detail === detail);
    if (same) {
      same.action = input.action ?? null;
      this.arm(same.id, duration);
      return same.id;
    }
    const notice: Notice = { id: this.nextId++, kind, title: input.title, detail, action: input.action ?? null, duration };
    const next = [...this.items, notice];
    while (next.length > MAX_VISIBLE) {
      // the oldest goes first, but an error waiting to be read outlasts the others
      const i = Math.max(0, next.slice(0, -1).findIndex((n) => n.kind !== "error"));
      this.clear(next.splice(i, 1)[0].id);
    }
    this.items = next;
    this.arm(notice.id, duration);
    return notice.id;
  }

  dismiss(id: number) {
    this.clear(id);
    this.items = this.items.filter((n) => n.id !== id);
  }

  /** Runs a notice's action and closes it. */
  act(n: Notice) {
    this.dismiss(n.id);
    n.action?.run();
  }

  pause() {
    if (this.paused) return;
    this.paused = true;
    const now = Date.now();
    for (const t of this.timers.values()) {
      clearTimeout(t.handle);
      t.handle = undefined;
      t.left = Math.max(0, t.left - (now - t.since));
    }
  }

  resume() {
    if (!this.paused) return;
    this.paused = false;
    for (const [id, t] of this.timers) {
      // a moment of grace after the pointer leaves, so a notice never vanishes right under it
      t.left = Math.max(t.left, 1200);
      t.since = Date.now();
      t.handle = setTimeout(() => this.dismiss(id), t.left);
    }
  }

  private arm(id: number, ms: number) {
    this.clear(id);
    if (ms <= 0) return;
    const t = { handle: undefined as ReturnType<typeof setTimeout> | undefined, left: ms, since: Date.now() };
    if (!this.paused) t.handle = setTimeout(() => this.dismiss(id), ms);
    this.timers.set(id, t);
  }

  private clear(id: number) {
    const t = this.timers.get(id);
    if (t) clearTimeout(t.handle);
    this.timers.delete(id);
  }
}

export const notifier = new Notifier();

export function notify(input: NoticeInput): number {
  return notifier.push(input);
}

export function dismiss(id: number) {
  notifier.dismiss(id);
}
