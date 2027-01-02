import { describe, it, expect } from "vitest";
import {
  COLLECTION_GRID_MAX_WIDTH,
  MEDIA_CARD_WIDTH,
  MOBILE_CARD_COLUMNS,
  MOBILE_COLLECTION_COLUMNS,
  collectionsGridLayout,
  largeCollectionsLayout,
  mediaGridLayout,
} from "@components/Collections/collectionGridLayout";

describe("mediaGridLayout", () => {
  it.each([
    [200, 1],
    [516, 2],
    [780, 2],
    [782, 3],
    [1047, 3],
    [1048, 4],
    [1314, 4],
    [3000, 4],
  ])("holds in %ipx %i cards per row", (width, columns) => {
    expect(mediaGridLayout(width, false).columns).toBe(columns);
  });

  it("never asks for more than the width, and keeps the gap within bounds", () => {
    for (let width = 250; width <= 2000; width += 1) {
      const { columns, gap } = mediaGridLayout(width, false);
      expect(columns * MEDIA_CARD_WIDTH + (columns - 1) * gap).toBeLessThanOrEqual(width);
      expect(gap).toBeGreaterThanOrEqual(16);
      expect(gap).toBeLessThanOrEqual(32);
    }
  });

  it("keeps the compact grid on a phone", () => {
    expect(mediaGridLayout(340, true).columns).toBe(MOBILE_CARD_COLUMNS);
  });
});

describe("collectionsGridLayout", () => {
  it.each([
    [400, 1],
    [675, 2],
    [728, 3],
    [975, 3],
    [976, 4],
    [1224, 4],
    [COLLECTION_GRID_MAX_WIDTH, 4],
  ])("holds in %ipx %i collections per row", (width, columns) => {
    expect(collectionsGridLayout(width, false).columns).toBe(columns);
  });

  it("shows the compact cards on a phone", () => {
    expect(collectionsGridLayout(370, true).columns).toBe(MOBILE_COLLECTION_COLUMNS);
  });
});

describe("largeCollectionsLayout", () => {
  it.each([
    ["one on a computer", false, 4, 1, { columns: 1, maxWidth: 520 }],
    ["two on a computer", false, 4, 2, { columns: 2, maxWidth: 1056 }],
    ["two where a single card holds", false, 1, 2, { columns: 1, maxWidth: 520 }],
    ["two on a phone", true, 2, 2, { columns: 1, maxWidth: 520 }],
    ["three", false, 4, 3, null],
  ])("lays out %s", (_case, isMobile, columns, count, layout) => {
    expect(largeCollectionsLayout(isMobile, columns, count, 1)).toEqual(layout);
  });

  it("is not for the last page of a longer list", () => {
    expect(largeCollectionsLayout(false, 4, 1, 2)).toBeNull();
  });
});
