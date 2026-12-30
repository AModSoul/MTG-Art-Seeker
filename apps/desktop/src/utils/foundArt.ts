import type { FoundArt } from "@/bindings/FoundArt";
import type { FoundSite } from "@/bindings/FoundSite";

/** What each site is called. */
export const FOUND_SITES: Record<FoundSite, string> = {
  wiki: "Wiki",
  danbooru: "Danbooru",
  wallhaven: "Wallhaven",
  deviantart: "DeviantArt",
  bluesky: "Bluesky",
  safebooru: "Safebooru.org",
  web: "Web search",
};

/** What's known of a picture besides its size. */
export function aboutFound(art: FoundArt): string {
  const by = art.artist ? `by ${art.artist}` : "artist not known";
  const details = [art.title, by, art.year && `posted ${art.year}`].filter(Boolean).join(", ");
  const larger = art.largerOnPage ? " Its page may have a larger copy." : "";
  const generated = art.maybeGenerated
    ? " Many newer pictures on this site are generated: check its page."
    : "";
  return `${details.charAt(0).toUpperCase()}${details.slice(1)}.${larger}${generated}`;
}
