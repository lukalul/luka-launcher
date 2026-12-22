// The players in a recording as a clip shows them: other names, other skins, who is hidden. The recording stays as it is.
import type { Cast, Change, Clip } from "./types";

/** One name in a recording; `near` = was close enough to be seen. */
export interface Player {
  name: string;
  near: boolean;
}

export const GROUPS = [["players", "Other players"], ["mobs", "Mobs"], ["items", "Items"]] as const;

/** Whether something is different in the video. An arm width alone is not: it belongs to a new skin. */
export const isChanged = (x: Change | undefined): boolean => !!x && ((!!x.name && x.name !== x.who) || !!x.skin || !!x.hide);

export const emptyCast = (): Cast => ({ people: [], hide: [] });

/** Only what is different, always in the same order, or nothing at all: the same changes give the same preview copy. */
export function tidy(cast: Partial<Cast> | undefined): Cast | undefined {
  const people = (cast?.people ?? []).map((x) => ({ ...x, name: x.name?.trim() })).filter(isChanged).map((x): Change => ({
    who: x.who,
    ...(x.name && x.name !== x.who ? { name: x.name } : {}),
    ...(x.skin ? { skin: x.skin, ...(x.from ? { from: x.from } : {}), ...(x.slim !== undefined ? { slim: x.slim } : {}) } : {}),
    ...(x.hide ? { hide: true } : {}),
  })).sort((a, b) => (a.who < b.who ? -1 : a.who > b.who ? 1 : 0));
  const hide = GROUPS.map(([id]) => id).filter((id) => cast?.hide?.includes(id));
  return people.length || hide.length ? { people, hide } : undefined;
}

/** These changes with one player's replaced. */
export function withChange(cast: Cast | undefined, who: string, over: Partial<Change>): Cast {
  const now = cast ?? emptyCast();
  const old = now.people.find((x) => x.who === who);
  return { ...now, people: [...now.people.filter((x) => x.who !== who), { ...old, ...over, who }] };
}

/** Everything the hidden game has to know to draw a clip: its look, and its players when some are changed. */
export function gameLook(c: Pick<Clip, "look" | "cast">): Record<string, string> {
  const out: Record<string, string> = { ...c.look };
  const cast = tidy(c.cast);
  cast?.people.forEach((x, i) => {
    out[`cast.${i}.who`] = x.who;
    if (x.name) out[`cast.${i}.name`] = x.name;
    if (x.skin) out[`cast.${i}.skin`] = x.skin;
    if (x.slim !== undefined) out[`cast.${i}.slim`] = String(x.slim);
    if (x.hide) out[`cast.${i}.hide`] = "true";
  });
  if (cast?.hide.length) out["cast.hide"] = cast.hide.join(",");
  return out;
}

/** Changed players first, then as the recording lists them; those a search leaves out are gone. */
export function sorted(players: Player[], cast: Cast | undefined, query = ""): Player[] {
  const changed = new Map((cast?.people ?? []).filter(isChanged).map((x) => [x.who, x]));
  const known = new Set(players.map((p) => p.name));
  // a clip can come from a project whose recording was replaced: its changes stay in reach
  const all = [...[...changed.keys()].filter((n) => !known.has(n)).map((name) => ({ name, near: false })), ...players];
  const q = query.trim().toLowerCase();
  const hit = (p: Player) => !q || p.name.toLowerCase().includes(q) || !!changed.get(p.name)?.name?.toLowerCase().includes(q);
  return [...all.filter((p) => changed.has(p.name)), ...all.filter((p) => !changed.has(p.name))].filter(hit);
}
