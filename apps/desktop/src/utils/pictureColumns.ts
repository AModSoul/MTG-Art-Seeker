/** The narrowest a column of pictures gets before there's one fewer, in pixels. */
const NARROWEST = 150;

const FEWEST = 2;
const MOST = 4;

/** The gap between two columns, in pixels. */
export const COLUMN_GAP = 10;

/** How much taller each picture's tile is than the picture, over its width: about a line of text,
 * and the gap to the next. */
const CAPTION = 0.2;

/** How many columns of pictures fit in `width` pixels. */
export function columnsFor(width: number): number {
  const fit = Math.floor((width + COLUMN_GAP) / (NARROWEST + COLUMN_GAP));
  return Math.min(MOST, Math.max(FEWEST, fit));
}

/** Deals `pictures` out to `count` columns, each to the shortest so far, so they end up about as
 * long as each other. `ratioOf` gives one's width over its height. */
export function dealOut<T>(
  pictures: readonly T[],
  count: number,
  ratioOf: (picture: T) => number,
): T[][] {
  const columns = Array.from({ length: count }, () => ({ pictures: [] as T[], height: 0 }));
  for (const picture of pictures) {
    // A hair's difference isn't worth going out of order for.
    const shortest = columns.reduce((a, b) => (b.height < a.height - 0.01 ? b : a));
    shortest.pictures.push(picture);
    shortest.height += 1 / ratioOf(picture) + CAPTION;
  }
  return columns.map((column) => column.pictures);
}
