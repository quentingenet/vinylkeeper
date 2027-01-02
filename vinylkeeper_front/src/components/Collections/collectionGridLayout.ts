/** Four cards per row at most in every list, even on a wide screen: more side by side are tiring to read */
const GRID_MAX_COLUMNS = 4;

/** The narrowest card of a collection: its switch and its three buttons still hold on one line */
const COLLECTION_CARD_MIN_WIDTH = 232;
export const COLLECTION_GRID_COLUMN_GAP = 16;

/** The width of the collections page. The cards share it: with fewer per row, they are wider. */
export const COLLECTION_GRID_MAX_WIDTH = 1480;

/** Collections per row on a phone: 2 compact cards, or 1 */
export const MOBILE_COLLECTION_COLUMNS: 1 | 2 = 2;

/**
 * Cards per row on a phone in the albums, artists and wishlist tabs of a collection: 2 for the compact
 * grid, 1 for one large card per row. The only switch: setting it back to 1 undoes the compact grid.
 */
export const MOBILE_CARD_COLUMNS: 1 | 2 = 2;

export const MEDIA_CARD_WIDTH = 250;
const MEDIA_GRID_MIN_GAP = 16;
const MEDIA_GRID_MAX_GAP = 32;

/** The cards per row and the pixels between them. The page size follows the columns, see pageSize.ts. */
export interface GridLayout {
  columns: number;
  gap: number;
}

const columnsIn = (width: number, cardWidth: number, gap: number, max: number) =>
  Math.min(max, Math.max(1, Math.floor((width + gap) / (cardWidth + gap))));

/** The albums, artists or wishlist of a collection: up to four cards per row, spread over the width */
export function mediaGridLayout(width: number, isMobile: boolean): GridLayout {
  if (isMobile) return { columns: MOBILE_CARD_COLUMNS, gap: MEDIA_GRID_MIN_GAP };
  const columns = columnsIn(width, MEDIA_CARD_WIDTH, MEDIA_GRID_MIN_GAP, GRID_MAX_COLUMNS);
  const spread = columns > 1 ? Math.floor((width - columns * MEDIA_CARD_WIDTH) / (columns - 1)) : MEDIA_GRID_MIN_GAP;
  return { columns, gap: Math.min(MEDIA_GRID_MAX_GAP, Math.max(MEDIA_GRID_MIN_GAP, spread)) };
}

/** The lists of collections */
export function collectionsGridLayout(width: number, isMobile: boolean): GridLayout {
  const columns = isMobile
    ? MOBILE_COLLECTION_COLUMNS
    : columnsIn(width, COLLECTION_CARD_MIN_WIDTH, COLLECTION_GRID_COLUMN_GAP, GRID_MAX_COLUMNS);
  return { columns, gap: COLLECTION_GRID_COLUMN_GAP };
}

/** A member with no more collections than this sees them as large cards */
const LARGE_CARDS_MAX_COLLECTIONS = 2;
const LARGE_COLLECTION_CARD_MAX_WIDTH = 520;

/**
 * The large cards of My collections: side by side, one above the other on a phone. Null with more
 * collections. `onPage` is all of them only when there is a single page.
 */
export function largeCollectionsLayout(
  isMobile: boolean,
  columns: number,
  onPage: number,
  totalPages: number
): { columns: number; maxWidth: number } | null {
  if (totalPages > 1 || onPage > LARGE_CARDS_MAX_COLLECTIONS) return null;
  const perRow = isMobile ? 1 : Math.max(1, Math.min(columns, onPage));
  return {
    columns: perRow,
    maxWidth: perRow * LARGE_COLLECTION_CARD_MAX_WIDTH + (perRow - 1) * COLLECTION_GRID_COLUMN_GAP,
  };
}
