// Motion rules in one place: short, eased, and off when the system asks for reduced motion.
import { cubicOut } from "svelte/easing";

export const reduced = () => typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Page and panel entrances: a 6 px rise with a fade. */
export const rise = (duration = 200) => ({ y: 6, duration: reduced() ? 0 : duration, easing: cubicOut });

export const fadeQuick = (duration = 140) => ({ duration: reduced() ? 0 : duration, easing: cubicOut });
