import { useCallback, useState } from "react";

/**
 * Page number of a list whose page size can change (the choice of the user, the width of the window).
 * Its first item is what is kept: with another size, the page is at once the one that holds it, never
 * the old page number with the new size.
 */
export function useListPage(pageSize: number): [number, (page: number) => void] {
  const [firstItem, setFirstItem] = useState(0);
  const setPage = useCallback((page: number) => setFirstItem((page - 1) * pageSize), [pageSize]);
  return [Math.floor(firstItem / pageSize) + 1, setPage];
}
