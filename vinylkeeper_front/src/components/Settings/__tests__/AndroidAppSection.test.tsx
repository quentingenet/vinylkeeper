import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import AndroidAppSection from "@components/Settings/AndroidAppSection";

const platform = vi.hoisted(() => ({ value: "web" }));
vi.mock("@utils/CapacitorUtils", () => ({ getPlatform: () => platform.value }));
const openStorePage = vi.hoisted(() => vi.fn());
vi.mock("@utils/appReview", () => ({ openStorePage }));

const STORE = "https://play.google.com/store/apps/details?id=org.vinylkeeper.app";
beforeEach(() => {
  platform.value = "web";
  vi.stubEnv("VITE_PLAY_STORE_URL", STORE);
});
afterEach(() => {
  cleanup();
  vi.unstubAllEnvs();
  vi.clearAllMocks();
});

describe("AndroidAppSection", () => {
  it("offers the Android app on the site", () => {
    render(<AndroidAppSection />);
    expect(screen.getByRole("link", { name: "See on Google Play" })).toHaveAttribute("href", STORE);
  });

  it("offers to rate the app in the Android app", async () => {
    platform.value = "android";
    render(<AndroidAppSection />);
    await userEvent.click(screen.getByRole("button", { name: "Rate on Google Play" }));
    expect(openStorePage).toHaveBeenCalledOnce();
    expect(screen.queryByText("Android app")).not.toBeInTheDocument();
  });

  it("shows nothing in the iOS app", () => {
    platform.value = "ios";
    const { container } = render(<AndroidAppSection />);
    expect(container).toBeEmptyDOMElement();
  });
});
