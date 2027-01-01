import { describe, it, expect } from "vitest";
import { COLLECTIONS_PAGE_SIZES, RECORDS_PAGE_SIZES, fullRowsPageSize, pageAtSize } from "@utils/pageSize";

describe("fullRowsPageSize", () => {
  it.each([
    [1, [8, 12, 24, 48]],
    [2, [8, 12, 24, 48]],
    [3, [9, 12, 24, 48]],
    [4, [8, 12, 24, 48]],
  ])("fills the rows of %i records, within what the API gives", (columns, sizes) => {
    expect(RECORDS_PAGE_SIZES.map((size) => fullRowsPageSize(size, columns))).toEqual(sizes);
  });

  it.each([
    [2, [6, 12, 24, 48]],
    [3, [6, 12, 24, 48]],
    [4, [8, 12, 24, 48]],
  ])("fills the rows of %i collections", (columns, sizes) => {
    expect(COLLECTIONS_PAGE_SIZES.map((size) => fullRowsPageSize(size, columns))).toEqual(sizes);
  });

  it("rounds down when a full row more is over the limit of the API", () => {
    expect(fullRowsPageSize(48, 7)).toBe(49);
    expect(fullRowsPageSize(50, 4)).toBe(48);
  });
});

describe("pageAtSize", () => {
  it("finds the page of the same first item", () => {
    expect(pageAtSize(1, 8, 48)).toBe(1);
    expect(pageAtSize(3, 8, 10)).toBe(2);
    expect(pageAtSize(3, 24, 8)).toBe(7);
  });
});
