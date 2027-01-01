import { useLayoutEffect } from "react";
import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { act, cleanup, render } from "@testing-library/react";
import { GRID_SETTLE_MS, useGridLayout } from "@hooks/useGridLayout";

let width = 1000;
let resized: () => void = () => {};
const seen: (number | null)[] = [];
const layoutFor = (available: number) => ({ columns: Math.floor(available / 250), gap: 16 });

function Probe() {
  const { rulerRef, layout } = useGridLayout(layoutFor);
  // Once per render shown: React may start one and give it up when the state is the same
  useLayoutEffect(() => {
    seen.push(layout?.columns ?? null);
  });
  return <div ref={rulerRef} />;
}

const resizeTo = (next: number) => {
  width = next;
  act(() => resized());
};
const wait = (ms: number) =>
  act(() => {
    vi.advanceTimersByTime(ms);
  });

beforeEach(() => {
  vi.useFakeTimers();
  width = 1100;
  seen.length = 0;
  // A 20px scrollbar: nothing more to leave out
  vi.spyOn(document.documentElement, "clientWidth", "get").mockReturnValue(window.innerWidth - 20);
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(() => ({ width }) as DOMRect);
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(callback: () => void) {
        resized = callback;
      }
      observe() {}
      disconnect() {}
    }
  );
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("useGridLayout", () => {
  it("knows the layout before the effects of the page run", () => {
    render(<Probe />);
    expect(seen).toEqual([null, 4]);
  });

  it("waits for the end of a resize, and changes once", () => {
    render(<Probe />);
    for (const step of [900, 700, 600]) {
      resizeTo(step);
      wait(GRID_SETTLE_MS / 2);
    }
    expect(seen).toEqual([null, 4]);

    wait(GRID_SETTLE_MS);
    expect(seen).toEqual([null, 4, 2]);
  });

  it("does not render again when the cards per row stay the same", () => {
    render(<Probe />);
    resizeTo(1050);
    wait(GRID_SETTLE_MS);
    expect(seen).toEqual([null, 4]);
  });

  it("gives the same layout with and without the scrollbar of the page", () => {
    width = 1000;
    render(<Probe />);
    vi.spyOn(document.documentElement, "clientWidth", "get").mockReturnValue(window.innerWidth);
    resizeTo(1017);
    wait(GRID_SETTLE_MS);
    expect(seen).toEqual([null, 4]);
  });
});
