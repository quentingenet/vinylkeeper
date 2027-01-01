import { useLayoutEffect, useRef, useState, type RefObject } from "react";
import useDetectMobile from "@hooks/useDetectMobile";
import type { GridLayout } from "@components/Collections/collectionGridLayout";

/** The side menu opens in about 200ms, and a window is resized step by step: only the end counts */
export const GRID_SETTLE_MS = 200;
/** The widest scrollbar of the desktop browsers */
const SCROLLBAR_WIDTH = 17;

/**
 * The width of the ruler, always less a scrollbar: it goes away while a page of cards loads, and the
 * cards per row would change each time. A popup hides it too, with a padding of the body in its place.
 */
function settledWidth(ruler: HTMLElement): number {
  const width = Math.floor(ruler.getBoundingClientRect().width);
  // No layout in the test DOM
  if (width <= 0) return window.innerWidth;
  const scrollbar =
    window.innerWidth - document.documentElement.clientWidth || parseFloat(document.body.style.paddingRight) || 0;
  return width - Math.max(0, SCROLLBAR_WIDTH - scrollbar);
}

/**
 * The cards per row in the width really available, which is not that of the window: the side menu takes
 * 60 or 240px. `rulerRef` goes on an empty element as wide as the grid, mounted as long as the page.
 * The layout is null on the first render only, and known before the first paint: a list shown once it
 * is there sends a single request, with the right page size. `layoutFor` must be a stable function.
 */
export function useGridLayout(
  layoutFor: (width: number, isMobile: boolean) => GridLayout
): { rulerRef: RefObject<HTMLDivElement | null>; layout: GridLayout | null } {
  const { isMobile } = useDetectMobile();
  const rulerRef = useRef<HTMLDivElement>(null);
  const measuredOnce = useRef(false);
  const [layout, setLayout] = useState<GridLayout | null>(null);

  useLayoutEffect(() => {
    const ruler = rulerRef.current;
    if (!ruler) return;
    let timer: ReturnType<typeof setTimeout> | undefined;

    const measure = () => {
      const next = layoutFor(settledWidth(ruler), isMobile);
      setLayout((shown) => (shown?.columns === next.columns && shown.gap === next.gap ? shown : next));
    };
    const measureOnceSettled = () => {
      clearTimeout(timer);
      timer = setTimeout(measure, GRID_SETTLE_MS);
    };

    if (measuredOnce.current) {
      measureOnceSettled();
    } else {
      measuredOnce.current = true;
      measure();
    }

    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measureOnceSettled);
    observer?.observe(ruler);
    if (!observer) window.addEventListener("resize", measureOnceSettled);
    return () => {
      clearTimeout(timer);
      observer?.disconnect();
      window.removeEventListener("resize", measureOnceSettled);
    };
  }, [isMobile, layoutFor]);

  return { rulerRef, layout };
}
