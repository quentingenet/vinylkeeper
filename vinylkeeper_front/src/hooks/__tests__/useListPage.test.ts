import { describe, it, expect } from "vitest";
import { act, renderHook } from "@testing-library/react";
import { useListPage } from "@hooks/useListPage";

describe("useListPage", () => {
  it("shows the page of the same first item at once when the size changes, and comes back to it", () => {
    const seen: [number, number][] = [];
    const { result, rerender } = renderHook(
      ({ size }) => {
        const list = useListPage(size);
        seen.push([size, list[0]]);
        return list;
      },
      { initialProps: { size: 8 } }
    );

    act(() => result.current[1](4));
    expect(result.current[0]).toBe(4);

    rerender({ size: 10 });
    rerender({ size: 8 });

    // Never page 4 of 10
    expect(seen).toEqual([[8, 1], [8, 4], [10, 3], [8, 4]]);
  });
});
