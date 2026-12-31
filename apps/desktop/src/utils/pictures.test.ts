import { describe, expect, it } from "vitest";

import { foundArt, pickedRow } from "@/__fixtures__/themed";
import { describePicture, PICK_ALONE, picturesOf, ratioOf } from "@/utils/pictures";

const pick = pickedRow.pick;

describe("picturesOf", () => {
  it("marks the one that was picked, where it was found", () => {
    const pictures = picturesOf(foundArt, pick, 2, "any");
    expect(pictures.map(({ key }) => key)).toEqual([1, 2, 3]);
    expect(pictures.map((picture) => picture.pick !== null)).toEqual([false, true, false]);
  });

  it("puts a pick from elsewhere first", () => {
    expect(picturesOf(foundArt, pick, null, "any").map(({ key }) => key)).toEqual([
      PICK_ALONE,
      1,
      2,
      3,
    ]);
    // It was among those of an earlier search.
    expect(picturesOf([], pick, 7, "any").map(({ key }) => key)).toEqual([PICK_ALONE]);
  });

  it("keeps the pick whatever shape is shown", () => {
    expect(picturesOf(foundArt, pick, 1, "tall").map(({ key }) => key)).toEqual([1, 2]);
    expect(picturesOf(foundArt, null, 1, "tall").map(({ key }) => key)).toEqual([2]);
  });
});

describe("ratioOf", () => {
  it("holds a strip to what a tile can show, and takes an unknown one as square", () => {
    const ratios = [{ width: 4000, height: 100 }, { width: 100, height: 4000 }, null].map((size) =>
      ratioOf({ key: 1, found: { ...foundArt[0]!, size }, pick: null }),
    );
    expect(ratios).toEqual([2.5, 0.5, 1]);
  });
});

describe("describePicture", () => {
  it("says who made it, where it's from, and what's special about it", () => {
    const [official, , small] = picturesOf(foundArt, pick, 1, "any");
    expect(official && describePicture(official)).toBe(
      "Picked, Wiki, 688 DPI, 1441 × 1432, by Jane Doe, official art",
    );
    expect(small && describePicture(small)).toBe("DeviantArt, 274 DPI, 600 × 420, by Mary-Major");
    const [alone] = picturesOf([], pick, null, "any");
    expect(alone && describePicture(alone)).toBe("Picked, Jane Doe, 1409 DPI, 3840 × 2160");
  });
});
