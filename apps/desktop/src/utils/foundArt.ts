import type { ArtShape } from "@/bindings/ArtShape";
import type { BoardRow } from "@/bindings/BoardRow";
import type { FoundArt } from "@/bindings/FoundArt";
import type { FoundSite } from "@/bindings/FoundSite";
import type { Theme } from "@/bindings/Theme";
import type { ChoiceOption } from "@/utils/options";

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

/** A shape of picture to look for or show, or every one. */
export type ShapeFilter = ArtShape | "any";

export const SHAPES: ChoiceOption<ShapeFilter>[] = [
  { value: "any", label: "Any shape" },
  { value: "wide", label: "Wide", hint: "Fits a normal card's art box" },
  { value: "square", label: "Square" },
  { value: "tall", label: "Tall", hint: "Fits a full-art card" },
];

/** The only shape of picture to look for, for `row` of a deck with `theme`; `null` for any. */
export function shapeFor(row: BoardRow, theme: Theme): ArtShape | null {
  if (row.shape === "deck") return theme.shape;
  return row.shape === "any" ? null : row.shape;
}

export function hasShape(art: FoundArt, filter: ShapeFilter): boolean {
  return filter === "any" || art.shape === filter;
}

/** What to say of a search that found nothing, when it was only for pictures of `wanted` shape or
 * any, and what to do next. */
export function nothingFound(wanted: ArtShape | null): { title: string; next: string } {
  return wanted
    ? {
        title: `Nothing ${wanted} found`,
        next: "Try other words or another shape, or look on a site.",
      }
    : { title: "Nothing found", next: "Try other words, or look on a site." };
}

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
