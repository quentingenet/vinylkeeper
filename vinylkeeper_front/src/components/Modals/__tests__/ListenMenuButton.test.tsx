import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { render, screen, cleanup, fireEvent, waitFor } from "@testing-library/react";

const native = vi.hoisted(() => ({ value: true, platform: "android" as "android" | "ios" }));
vi.mock("@utils/CapacitorUtils", () => ({
  isCapacitorPlatform: () => native.value,
  getPlatform: () => (native.value ? native.platform : "web"),
}));

const launcher = vi.hoisted(() => ({ open: vi.fn() }));
vi.mock("@capacitor/core", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@capacitor/core")>()),
  registerPlugin: () => launcher,
}));
const browser = vi.hoisted(() => ({ open: vi.fn() }));
vi.mock("@capacitor/browser", () => ({ Browser: browser }));
vi.mock("@utils/logger", () => ({ logger: { error: vi.fn(), warn: vi.fn() } }));

import ListenMenuButton from "../ListenMenuButton";

const openMenu = () => {
  render(<ListenMenuButton itemTitle="Kind Of Blue" itemArtist="Miles Davis" itemType="album" />);
  fireEvent.click(screen.getByRole("button", { name: "Listen" }));
};

describe("ListenMenuButton", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    native.value = true;
    native.platform = "android";
    vi.stubEnv("VITE_SPOTIFY_WEB_URL", "https://open.spotify.com/search");
    vi.stubEnv("VITE_SPOTIFY_MOBILE_URL", "spotify:search");
    vi.stubEnv("VITE_DEEZER_MOBILE_URL", "");
    vi.stubEnv("VITE_DEEZER_WEB_URL", "https://www.deezer.com/search");
    vi.stubEnv("VITE_YOUTUBE_MUSIC_URL", "https://music.youtube.com/search");
  });
  afterEach(() => {
    cleanup();
    vi.unstubAllEnvs();
  });

  it("asks the system for the music app instead of following the link", () => {
    launcher.open.mockResolvedValue({ opened: "app" });
    openMenu();

    const notFollowed = fireEvent.click(screen.getByRole("menuitem", { name: /Listen on Spotify/ }));

    expect(notFollowed).toBe(false);
    expect(launcher.open).toHaveBeenCalledWith({
      url: "spotify:search:Miles%20Davis%20Kind%20Of%20Blue",
      packageName: "com.spotify.music",
      fallbackUrl: "https://open.spotify.com/search/Miles%20Davis%20Kind%20Of%20Blue",
    });
  });

  it("opens the web page in a Custom Tab when the launcher fails", async () => {
    launcher.open.mockRejectedValue(new Error("not implemented"));
    openMenu();

    fireEvent.click(screen.getByRole("menuitem", { name: /Listen on YouTube Music/ }));

    await vi.waitFor(() =>
      expect(browser.open).toHaveBeenCalledWith({
        url: "https://music.youtube.com/search?q=Miles%20Davis%20Kind%20Of%20Blue",
      })
    );
  });

  it("keeps a plain link in a browser: no launcher", () => {
    native.value = false;
    openMenu();

    fireEvent.click(screen.getByRole("menuitem", { name: /Listen on Spotify/ }));

    expect(launcher.open).not.toHaveBeenCalled();
  });

  it("on iOS, asks the system for Deezer, whose search link would open the site", () => {
    native.platform = "ios";
    launcher.open.mockResolvedValue({ opened: "app" });
    openMenu();

    const followed = fireEvent.click(screen.getByRole("menuitem", { name: /Listen on Deezer/ }));

    expect(followed).toBe(false);
    expect(launcher.open).toHaveBeenCalledWith({
      url: "deezer://www.deezer.com/search/Miles%20Davis%20Kind%20Of%20Blue",
      packageName: "deezer.android.app",
      fallbackUrl: "https://www.deezer.com/search/Miles%20Davis%20Kind%20Of%20Blue",
    });
  });

  it.each([
    ["Spotify", "https://open.spotify.com/search/Miles%20Davis%20Kind%20Of%20Blue"],
    ["YouTube Music", "https://music.youtube.com/search?q=Miles%20Davis%20Kind%20Of%20Blue"],
  ])("on iOS, follows the plain https link of %s, which iOS opens in the app", (name, href) => {
    native.platform = "ios";
    openMenu();

    const link = screen.getByRole("menuitem", { name: new RegExp(`Listen on ${name}`) });
    const followed = fireEvent.click(link);

    expect(followed).toBe(true);
    expect(link).toHaveAttribute("href", href);
    expect(launcher.open).not.toHaveBeenCalled();
    expect(browser.open).not.toHaveBeenCalled();
  });

  it("shows the platforms only once the button is pressed, and folds them after a choice", async () => {
    native.value = false;
    render(<ListenMenuButton itemTitle="Miles Davis" itemArtist="" itemType="artist" />);
    expect(screen.queryByRole("menuitem")).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Listen" }));
    expect(screen.getAllByRole("menuitem").map((row) => row.tagName)).toEqual(["A", "A", "A"]);
    fireEvent.click(screen.getByRole("menuitem", { name: /Listen on Deezer/ }));

    await waitFor(() => expect(screen.queryByRole("menuitem")).not.toBeInTheDocument());
  });
});
