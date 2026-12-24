import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { act, cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router-dom";
import AndroidAppBanner from "@components/AndroidApp/AndroidAppBanner";

const platform = vi.hoisted(() => ({ value: "web" }));
vi.mock("@utils/CapacitorUtils", () => ({ getPlatform: () => platform.value }));
const session = vi.hoisted(() => ({ loggedIn: true }));
vi.mock("@contexts/UserContext", () => ({ useUserContext: () => ({ isUserLoggedIn: session.loggedIn }) }));

const STORE = "https://play.google.com/store/apps/details?id=org.vinylkeeper.app";
const ANDROID = "Mozilla/5.0 (Linux; Android 16; Pixel 9) Chrome/150.0 Mobile Safari/537.36";
const DAY = 24 * 60 * 60 * 1000;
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
  session.loggedIn = true;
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
    const later = Date.now() + 31 * DAY;
    vi.spyOn(Date, "now").mockReturnValue(later);
    await renderAt();
    expect(banner()).toBeInTheDocument();
  });

  it("hides for 90 days after Install", async () => {
    const now = Date.now();
    await renderAt();
    await userEvent.click(screen.getByRole("link", { name: "Install" }));
    expect(banner()).not.toBeInTheDocument();

    cleanup();
    vi.spyOn(Date, "now").mockReturnValue(now + 60 * DAY);
    await renderAt();
    expect(banner()).not.toBeInTheDocument();

    cleanup();
    vi.spyOn(Date, "now").mockReturnValue(now + 91 * DAY);
    await renderAt();
    expect(banner()).toBeInTheDocument();
  });

  it("keeps the Later choice of the first version (30 days)", async () => {
    localStorage.setItem("android_app_banner_snoozed_at", String(Date.now() - 10 * DAY));
    await renderAt();
    expect(banner()).not.toBeInTheDocument();
  });

  it("opens the page in the app when Chrome tells it is installed", async () => {
    setNavigator("getInstalledRelatedApps", async () => [{ platform: "play", id: "org.vinylkeeper.app" }]);
    await renderAt("/collections/42");
    expect(screen.getByText("The app is installed on this phone.")).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "Install" })).not.toBeInTheDocument();
    const open = screen.getByRole("link", { name: "Open in the app" });
    expect(open).toHaveAttribute(
      "href",
      `intent://open/collections/42#Intent;scheme=org.vinylkeeper.app;package=org.vinylkeeper.app;S.browser_fallback_url=${encodeURIComponent(STORE)};end`
    );
    expect(open).not.toHaveAttribute("target");

    await userEvent.click(open);
    expect(banner()).not.toBeInTheDocument();
    cleanup();
    vi.spyOn(Date, "now").mockReturnValue(Date.now() + 31 * DAY);
    await renderAt("/collections/42");
    expect(banner()).toBeInTheDocument();
  });

  it("offers nothing when the app is installed and the page is not one it opens", async () => {
    setNavigator("getInstalledRelatedApps", async () => [{ platform: "play", id: "org.vinylkeeper.app" }]);
    await renderAt("/terms");
    expect(banner()).not.toBeInTheDocument();
  });

  it.each([
    ["on an iPhone", () => setNavigator("userAgent", "Mozilla/5.0 (iPhone; CPU iPhone OS 26_0 like Mac OS X)")],
    ["in the Android app", () => (platform.value = "android")],
    ["without the address of the app", () => vi.stubEnv("VITE_PLAY_STORE_URL", "")],
  ])("shows nothing %s", async (_case, arrange) => {
    arrange();
    await renderAt();
    expect(banner()).not.toBeInTheDocument();
  });

  it("leaves the landing page to its own link for visitors", async () => {
    session.loggedIn = false;
    await renderAt("/");
    expect(banner()).not.toBeInTheDocument();
    cleanup();
    await renderAt("/collections");
    expect(banner()).not.toBeInTheDocument();
  });

  it.each(["/atlas", "/terms", "/shared/0123456789abcdef0123456789abcdef"])(
    "shows it to visitors on %s",
    async (path) => {
      session.loggedIn = false;
      await renderAt(path);
      expect(banner()).toBeInTheDocument();
    }
  );

  it.each(["/reset-password", "/confirm-email", "/discogs/callback"])("shows nothing on %s", async (path) => {
    await renderAt(path);
    expect(banner()).not.toBeInTheDocument();
  });
});
