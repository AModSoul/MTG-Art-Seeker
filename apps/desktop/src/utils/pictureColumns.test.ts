import { describe, expect, it } from "vitest";

import { columnsFor, dealOut } from "@/utils/pictureColumns";

describe("columnsFor", () => {
  it("has two to four, as they fit", () => {
    expect([0, 300, 469, 470, 629, 630, 2000].map(columnsFor)).toEqual([2, 2, 2, 3, 3, 4, 4]);
  });
});

describe("dealOut", () => {
  it("fills across, then wherever there's room", () => {
    // The second is tall, so the third and fourth go under the first.
    const ratios: Record<string, number> = { a: 1, b: 0.4, c: 1, d: 1, e: 1 };
    const columns = dealOut(["a", "b", "c", "d", "e"], 2, (name) => ratios[name] ?? 1);
    expect(columns).toEqual([
      ["a", "c", "d"],
      ["b", "e"],
    ]);
  });

  it("leaves a column empty rather than stretch one picture", () => {
    expect(dealOut(["a"], 3, () => 1)).toEqual([["a"], [], []]);
  });
});
