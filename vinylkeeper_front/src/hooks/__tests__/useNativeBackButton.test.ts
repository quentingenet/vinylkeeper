import { describe, it, expect, vi, beforeEach } from "vitest";
import { renderHook, waitFor } from "@testing-library/react";
import { useNativeBackButton } from "@hooks/useNativeBackButton";

const native = vi.hoisted(() => ({ value: true }));
vi.mock("@utils/CapacitorUtils", () => ({ isCapacitorPlatform: () => native.value }));
const app = vi.hoisted(() => ({
  addListener: vi.fn<(event: string, callback: () => void) => Promise<{ remove: () => void }>>(),
  remove: vi.fn(),
}));
vi.mock("@capacitor/app", () => ({ App: app }));

beforeEach(() => {
  vi.clearAllMocks();
  native.value = true;
  app.addListener.mockResolvedValue({ remove: app.remove });
});

describe("useNativeBackButton", () => {
  it("listens only while enabled, and calls the latest handler", async () => {
    const first = vi.fn();
    const latest = vi.fn();
    const { rerender } = renderHook(({ onBack, enabled }) => useNativeBackButton(onBack, enabled), {
      initialProps: { onBack: first, enabled: false },
    });
    expect(app.addListener).not.toHaveBeenCalled();

    rerender({ onBack: first, enabled: true });
    rerender({ onBack: latest, enabled: true });
    expect(app.addListener).toHaveBeenCalledTimes(1);
    app.addListener.mock.calls[0][1]();
    expect(latest).toHaveBeenCalledTimes(1);
    expect(first).not.toHaveBeenCalled();

    rerender({ onBack: latest, enabled: false });
    await waitFor(() => expect(app.remove).toHaveBeenCalled());
  });

  it("does nothing in a browser", () => {
    native.value = false;
    renderHook(() => useNativeBackButton(vi.fn()));
    expect(app.addListener).not.toHaveBeenCalled();
  });
});
