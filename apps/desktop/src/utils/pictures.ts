import type { FoundArt } from "@/bindings/FoundArt";
import type { PickedArt } from "@/bindings/PickedArt";
import { FOUND_SITES, hasShape, type ShapeFilter } from "@/utils/foundArt";

/** A picture for a card: one that was found for it, the one picked for it, or both. */
export type Picture =
  | { key: number; found: FoundArt; pick: null }
  | { key: number; found: FoundArt; pick: PickedArt }
  | { key: typeof PICK_ALONE; found: null; pick: PickedArt };

/** Names a pick that isn't among those found: it was found earlier, or saved from a site. */
export const PICK_ALONE = "pick";

/** The pictures to show for a card: its pick, whatever its shape, and those found of the shape
 * the user wants. `chosen` is which of those found the pick is, if it's one. */
export function picturesOf(
  found: readonly FoundArt[],
  pick: PickedArt | null,
  chosen: number | null,
  shape: ShapeFilter,
): Picture[] {
  const isPick = (art: FoundArt) => pick !== null && art.id === chosen;
  const pictures: Picture[] = found
    .filter((art) => isPick(art) || hasShape(art, shape))
    .map((art) => ({ key: art.id, found: art, pick: isPick(art) ? pick : null }) as const);
  return pick && !found.some(isPick)
    ? [{ key: PICK_ALONE, found: null, pick }, ...pictures]
    : pictures;
}

/** A picture's width over its height, held to what a tile can show. */
export function ratioOf({ found, pick }: Picture): number {
  const size = found?.size ?? pick?.size;
  if (!size || size.width === 0 || size.height === 0) return 1;
  return Math.min(2.5, Math.max(0.5, size.width / size.height));
}

/** Where a picture is from, and how it would print: what's written under it. */
export function captionOf({ found, pick }: Picture): { from: string; dpi: string } {
  const print = found?.print ?? pick?.print;
  return {
    from: found ? FOUND_SITES[found.site] : pick.artist || "Your pick",
    dpi: print ? `${print.dpi} DPI` : "Size not known",
  };
}

/** What tells a picture from the others, in words: what's written on it and under it, then the
 * rest. */
export function describePicture(picture: Picture): string {
  const { found, pick } = picture;
  const { from, dpi } = captionOf(picture);
  const size = found?.size ?? pick?.size;
  const artist = pick?.artist || found?.artist;
  return [
    pick && "Picked",
    from,
    dpi,
    size && `${size.width} × ${size.height}`,
    artist && artist !== from && `by ${artist}`,
    found?.official && "official art",
  ]
    .filter(Boolean)
    .join(", ");
}
