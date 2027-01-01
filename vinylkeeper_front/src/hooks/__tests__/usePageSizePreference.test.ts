import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { act, renderHook } from "@testing-library/react";
import { usePageSizePreference } from "@hooks/usePageSizePreference";

const KEY = "sizes";
const render = () => renderHook(() => usePageSizePreference(KEY, [8, 12, 24]));

beforeEach(() => localStorage.clear());
afterEach(() => vi.restoreAllMocks());

describe("usePageSizePreference", () => {
  it("starts at the first size, and finds the one chosen at the next visit", () => {
    const { result } = render();
    expect(result.current[0]).toBe(8);

    act(() => result.current[1](24));

    expect(result.current[0]).toBe(24);
    expect(render().result.current[0]).toBe(24);
  });

  it.each(["", "all", "-8", "9", "800", "null"])("ignores the stored value %j", (stored) => {
    localStorage.setItem(KEY, stored);
    expect(render().result.current[0]).toBe(8);
  });

  it("works without storage", () => {
    vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => {
      throw new Error("refused");
    });
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("refused");
    });
    const { result } = render();
    act(() => result.current[1](12));
    expect(result.current[0]).toBe(12);
  });
});
