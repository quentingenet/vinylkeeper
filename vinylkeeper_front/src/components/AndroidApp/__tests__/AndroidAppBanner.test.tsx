import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { act, cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router-dom";
import AndroidAppBanner from "@components/AndroidApp/AndroidAppBanner";

const platform = vi.hoisted(() => ({ value: "web" }));
vi.mock("@utils/CapacitorUtils", () => ({ getPlatform: () => platform.value }));
vi.mock("@contexts/UserContext", () => ({ useUserContext: () => ({ isUserLoggedIn: false }) }));

const STORE = "https://play.google.com/store/apps/details?id=org.vinylkeeper.app";
const ANDROID = "Mozilla/5.0 (Linux; Android 16; Pixel 9) Chrome/150.0 Mobile Safari/537.36";
const setNavigator = (key: string, value: unknown) =>
  Object.defineProperty(window.navigator, key, { value, configurable: true });

const renderAt = async (path = "/") => {
  render(
    <MemoryRouter initialEntries={[path]}>
      <AndroidAppBanner />
    </MemoryRouter>
  );
  await act(async () => {});
};
const banner = () => screen.queryByRole("region", { name: "Vinyl Keeper for Android" });

beforeEach(() => {
  vi.stubEnv("VITE_PLAY_STORE_URL", STORE);
  localStorage.clear();
  platform.value = "web";
  setNavigator("userAgent", ANDROID);
  setNavigator("getInstalledRelatedApps", undefined);
});
afterEach(() => {
  cleanup();
  vi.unstubAllEnvs();
  vi.restoreAllMocks();
});

describe("AndroidAppBanner", () => {
  it("links to Google Play in an Android browser", async () => {
    await renderAt();
    expect(banner()).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Install" })).toHaveAttribute("href", STORE);
  });

  it("stays hidden for 30 days after Later", async () => {
    await renderAt();
    await userEvent.click(screen.getByRole("button", { name: "Later" }));
    expect(banner()).not.toBeInTheDocument();

    cleanup();
    await renderAt();
    expect(banner()).not.toBeInTheDocument();

    cleanup();
    const later = Date.now() + 31 * 24 * 60 * 60 * 1000;
    vi.spyOn(Date, "now").mockReturnValue(later);
    await renderAt();
    expect(banner()).toBeInTheDocument();
  });

  it.each([
    ["on an iPhone", () => setNavigator("userAgent", "Mozilla/5.0 (iPhone; CPU iPhone OS 26_0 like Mac OS X)")],
    ["in the Android app", () => (platform.value = "android")],
    ["without the address of the app", () => vi.stubEnv("VITE_PLAY_STORE_URL", "")],
    [
      "when the app is installed",
      () => setNavigator("getInstalledRelatedApps", async () => [{ platform: "play", id: "org.vinylkeeper.app" }]),
    ],
  ])("shows nothing %s", async (_case, arrange) => {
    arrange();
    await renderAt();
    expect(banner()).not.toBeInTheDocument();
  });

  it.each(["/reset-password", "/confirm-email", "/discogs/callback"])("shows nothing on %s", async (path) => {
    await renderAt(path);
    expect(banner()).not.toBeInTheDocument();
  });
});
