/** The sizes offered in the lists. 48 at most: the API gives 50 records. */
export const RECORDS_PAGE_SIZES: readonly number[] = [8, 12, 24, 48];
export const COLLECTIONS_PAGE_SIZES: readonly number[] = [6, 12, 24, 48];

/** The most the API gives for a page of records, artists or wishes */
const MAX_PAGE_SIZE = 50;

/** The size chosen, rounded to full rows of cards: 8 is 9 with three cards per row. */
export function fullRowsPageSize(size: number, columns: number): number {
  const rounded = Math.ceil(size / columns) * columns;
  return rounded <= MAX_PAGE_SIZE ? rounded : Math.floor(MAX_PAGE_SIZE / columns) * columns;
}

/** The page that holds, with another page size, the first item of this one. */
export const pageAtSize = (page: number, size: number, nextSize: number): number =>
  Math.floor(((page - 1) * size) / nextSize) + 1;
