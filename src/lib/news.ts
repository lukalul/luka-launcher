// A release from the update list, as the News page shows it: headings, notes with pictures, notes without.
import type { Release } from "./api";

export interface Note {
  index: number;
  /** "Pack Maker" of "Pack Maker: build your own ..."; empty when the note has no name */
  title: string;
  text: string;
  alt: string | null;
}

export interface Group {
  title: string;
  shown: Note[];
  plain: Note[];
}

export function splitNote(note: string): { title: string; text: string } {
  const at = note.indexOf(": ");
  if (at < 1 || at > 40) return { title: "", text: note };
  const text = note.slice(at + 2);
  return { title: note.slice(0, at), text: text.charAt(0).toUpperCase() + text.slice(1) };
}

export function groups(release: Release): Group[] {
  const alt = new Map(release.pictures.map((p) => [p.note, p.alt]));
  const notes = release.notes.map((note, index): Note => {
    const picture = alt.get(index) ?? null;
    return { index, alt: picture, ...(picture === null ? { title: "", text: note } : splitNote(note)) };
  });
  const out: Group[] = [];
  let from = 0;
  const add = (title: string, some: Note[]) => {
    if (some.length) out.push({ title, shown: some.filter((n) => n.alt !== null), plain: some.filter((n) => n.alt === null) });
  };
  for (const s of release.sections) {
    add(s.title, notes.slice(from, from + s.count));
    from += s.count;
  }
  add("", notes.slice(from)); // lists without headings, and anything the headings leave over
  return out;
}
