// The pictures behind the window: taken in luka itself, one per Minecraft version, and one soft copy for the pages.
import one from "../assets/scene-0.webp";
import two from "../assets/scene-1.webp";
import three from "../assets/scene-2.webp";
import soft from "../assets/scene-blur.webp";

export { soft };

export function sceneOf(version: string | undefined): string {
  return version === "1.7.10" ? two : version === "1.8.9" || !version ? one : three;
}
