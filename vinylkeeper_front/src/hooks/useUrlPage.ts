import { useCallback } from "react";
import { useSearchParams } from "react-router-dom";
import { pageAtSize } from "@utils/pageSize";

/** The parameter that says, next to a page number, with how many items per page it was counted */
const sizeParamOf = (param: string) => `${param}_size`;

/** Takes a page number out of the URL: back to the first page */
export function deleteUrlPage(params: URLSearchParams, param: string): void {
  params.delete(param);
  params.delete(sizeParamOf(param));
}

const positiveInteger = (text: string | null): number | null => {
  const parsed = Number(text);
  return Number.isInteger(parsed) && parsed >= 1 ? parsed : null;
};

/**
 * Page number of a paginated list, kept in the URL: back from a detail page, the browser
 * or Android back button returns to the same page. Page 1 leaves the URL clean.
 *
 * With `pageSize`, the URL keeps the size the page was counted with. When it is no longer that of the
 * list (the choice of the user, the width of the window), the page is the one that holds the same first item.
 */
export function useUrlPage(param: string, pageSize?: number): [number, (page: number) => void] {
  const [searchParams, setSearchParams] = useSearchParams();
  const urlPage = positiveInteger(searchParams.get(param)) ?? 1;
  const urlSize = positiveInteger(searchParams.get(sizeParamOf(param)));
  const page = pageSize && urlSize ? pageAtSize(urlPage, urlSize, pageSize) : urlPage;

  const setPage = useCallback(
    (nextPage: number) => {
      setSearchParams(
        (previous) => {
          const next = new URLSearchParams(previous);
          deleteUrlPage(next, param);
          if (nextPage > 1) {
            next.set(param, String(nextPage));
            if (pageSize) next.set(sizeParamOf(param), String(pageSize));
          }
          return next;
        },
        // Changing page replaces the entry: back leaves the list instead of stepping through pages
        { replace: true }
      );
    },
    [param, pageSize, setSearchParams]
  );

  return [page, setPage];
}
