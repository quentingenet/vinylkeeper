import { useCallback, useState } from "react";

/** Where the page sizes chosen are kept, on this device */
export const RECORDS_PAGE_SIZE_KEY = "vk_records_page_size";
export const COLLECTIONS_PAGE_SIZE_KEY = "vk_collections_page_size";

function storedSize(key: string, sizes: readonly number[]): number {
  try {
    const stored = Number(localStorage.getItem(key));
    return sizes.includes(stored) ? stored : sizes[0];
  } catch {
    // Storage refused by the browser: the default size
    return sizes[0];
  }
}

/** The page size chosen among `sizes`, the first one by default, found again at the next visit. */
export function usePageSizePreference(key: string, sizes: readonly number[]): [number, (size: number) => void] {
  const [size, setSize] = useState(() => storedSize(key, sizes));

  const chooseSize = useCallback(
    (next: number) => {
      setSize(next);
      try {
        localStorage.setItem(key, String(next));
      } catch {
        // Storage refused or full: the choice lasts until the page is left
      }
    },
    [key]
  );

  return [size, chooseSize];
}
