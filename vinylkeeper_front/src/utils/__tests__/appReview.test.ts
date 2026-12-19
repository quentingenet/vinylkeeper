import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { openStorePage, recordAddedInApp, recordAppUse } from "@utils/appReview";

const platform = vi.hoisted(() => ({ value: "android" }));
vi.mock("@utils/CapacitorUtils", () => ({ getPlatform: () => platform.value }));
vi.mock("@utils/logger", () => ({ logger: { error: vi.fn(), warn: vi.fn() } }));
const plugin = vi.hoisted(() => ({ requestReview: vi.fn(), openAppStore: vi.fn() }));
vi.mock("@capawesome/capacitor-app-review", () => ({ AppReview: plugin }));

const useOnDays = (count: number) => {
  for (let day = 1; day <= count; day++) {
    vi.setSystemTime(new Date(2026, 0, day, 12));
    recordAppUse();
  }
};
const addRecords = (count: number) => {
  for (let i = 0; i < count; i++) recordAddedInApp();
  vi.advanceTimersByTime(3000);
};

beforeEach(() => {
  vi.useFakeTimers();
  localStorage.clear();
  platform.value = "android";
  plugin.requestReview.mockResolvedValue(undefined);
  plugin.openAppStore.mockResolvedValue(undefined);
});
afterEach(() => {
  vi.useRealTimers();
  vi.clearAllMocks();
});

describe("review request", () => {
  it("asks once after 5 days of use and 10 records", () => {
    useOnDays(5);
    addRecords(9);
    expect(plugin.requestReview).not.toHaveBeenCalled();
    addRecords(1);
    expect(plugin.requestReview).toHaveBeenCalledTimes(1);
    addRecords(5);
    expect(plugin.requestReview).toHaveBeenCalledTimes(1);
  });

  it("counts a day once, however many launches", () => {
    useOnDays(4);
    recordAppUse();
    addRecords(20);
    expect(plugin.requestReview).not.toHaveBeenCalled();
  });

  it("asks again only after 90 days", () => {
    useOnDays(5);
    addRecords(10);
    vi.setSystemTime(new Date(2026, 2, 1));
    addRecords(1);
    expect(plugin.requestReview).toHaveBeenCalledTimes(1);
    vi.setSystemTime(new Date(2026, 5, 1));
    addRecords(1);
    expect(plugin.requestReview).toHaveBeenCalledTimes(2);
  });

  it.each(["web", "ios"])("does nothing on %s", (value) => {
    platform.value = value;
    useOnDays(6);
    addRecords(12);
    expect(plugin.requestReview).not.toHaveBeenCalled();
    expect(localStorage.length).toBe(0);
  });

  it("opens Google Play from the button", async () => {
    await openStorePage();
    expect(plugin.openAppStore).toHaveBeenCalledWith({ androidStorePackageName: "com.android.vending" });
  });
});
