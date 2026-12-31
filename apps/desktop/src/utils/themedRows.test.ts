import { describe, expect, it } from "vitest";

import { hyrule, originalRow, pickedRow, smallRow, wantedRow } from "@/__fixtures__/themed";
import type { BoardRow } from "@/bindings/BoardRow";
import { groupRows, isWanting, rowName, type RowSort, sortRows } from "@/utils/themedRows";

const placed = (rows: BoardRow[]) => rows.map((row, at) => ({ row, at }));
const names = (rows: BoardRow[], sort: RowSort) =>
  sortRows(placed(rows), sort).map(({ row }) => rowName(row));

describe("sortRows", () => {
  it("keeps the deck's order, with a card's faces together", () => {
    const back = { ...wantedRow, nickname: "Its back" };
    expect(names([wantedRow, pickedRow, back], "deck")).toEqual([
      "The Triforce",
      "Its back",
      "Hyrule Castle",
    ]);
  });

  it("goes by either name, whatever article it has", () => {
    const sword = { ...wantedRow, nickname: "The Master Sword", face: null, name: "Zuran Orb" };
    expect(names([wantedRow, sword, pickedRow], "name")).toEqual([
      "Hyrule Castle",
      "The Master Sword",
      "The Triforce",
    ]);
    expect(names([sword, wantedRow, pickedRow], "card")).toEqual([
      "Hyrule Castle",
      "The Triforce",
      "The Master Sword",
    ]);
  });

  it("puts those that need art first, or last", () => {
    const rows = [originalRow, pickedRow, wantedRow].map((row, card) => ({ ...row, card }));
    expect(names(rows, "wanting")).toEqual(["The Triforce", "Hyrule Castle", "Swamp"]);
    expect(names(rows, "picked")).toEqual(["Hyrule Castle", "Swamp", "The Triforce"]);
  });

  it("leaves nothing out", () => {
    expect(sortRows(placed(hyrule.rows), "name")).toHaveLength(hyrule.rows.length);
    expect(hyrule.rows.filter(isWanting)).toHaveLength(2);
  });
});

describe("groupRows", () => {
  it("groups by what the art should show, and puts the rest last", () => {
    const groups = groupRows(placed([smallRow, pickedRow, wantedRow]));
    expect(groups.map(({ label, rows }) => [label, rows.length])).toEqual([
      ["Items", 1],
      ["Places", 1],
      ["No category", 1],
    ]);
  });

  it("goes by the first wish that says what it is", () => {
    const wishes = [{ name: "Gold", kind: null, aliases: [] }, ...pickedRow.wishes];
    expect(groupRows(placed([{ ...pickedRow, wishes }]))[0]?.label).toBe("Places");
  });
});
