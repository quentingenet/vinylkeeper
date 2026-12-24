import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import MobileAppLinks from "@components/Landpage/MobileAppLinks";

const platform = vi.hoisted(() => ({ value: "web" }));
vi.mock("@utils/CapacitorUtils", () => ({ getPlatform: () => platform.value }));

const STORE = "https://play.google.com/store/apps/details?id=org.vinylkeeper.app";
const DESKTOP = "Mozilla/5.0 (X11; Linux x86_64; rv:150.0) Gecko/20100101 Firefox/150.0";
const ANDROID = "Mozilla/5.0 (Linux; Android 16; Pixel 9) Chrome/150.0 Mobile Safari/537.36";
const IPHONE = "Mozilla/5.0 (iPhone; CPU iPhone OS 26_0 like Mac OS X) AppleWebKit/605.1.15 Mobile/15E148";
const IPADOS = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 Version/26.0 Safari/605.1.15";
const setNavigator = (key: string, value: unknown) =>
  Object.defineProperty(window.navigator, key, { value, configurable: true });
const playLink = () => screen.queryByRole("link", { name: "Get the app on Google Play" });
const iphone = () => screen.queryByLabelText("iPhone app on the App Store, coming soon");

beforeEach(() => {
  vi.stubEnv("VITE_PLAY_STORE_URL", STORE);
  platform.value = "web";
  setNavigator("userAgent", DESKTOP);
  setNavigator("maxTouchPoints", 0);
});
afterEach(() => {
  cleanup();
  vi.unstubAllEnvs();
});

describe("MobileAppLinks", () => {
  it("shows only Google Play on an Android phone", () => {
    setNavigator("userAgent", ANDROID);
    render(<MobileAppLinks />);
    expect(playLink()).toHaveAttribute("href", STORE);
    expect(iphone()).not.toBeInTheDocument();
  });

  it.each([
    ["an iPhone", IPHONE, 5],
    ["an iPad", IPADOS, 5],
  ])("shows only the iPhone app on %s", (_case, userAgent, touchPoints) => {
    setNavigator("userAgent", userAgent);
    setNavigator("maxTouchPoints", touchPoints);
    render(<MobileAppLinks />);
    expect(iphone()).toBeInTheDocument();
    expect(playLink()).not.toBeInTheDocument();
  });

  it.each([
    ["on a computer", () => undefined],
    ["on a Mac, without a touch screen", () => setNavigator("userAgent", IPADOS)],
    ["in the Android app", () => (platform.value = "android")],
    ["in the iOS app", () => (platform.value = "ios")],
    [
      "on an Android phone without the address of Google Play",
      () => {
        setNavigator("userAgent", ANDROID);
        vi.stubEnv("VITE_PLAY_STORE_URL", "");
      },
    ],
  ])("shows nothing %s", (_case, arrange) => {
    arrange();
    const { container } = render(<MobileAppLinks />);
    expect(container).toBeEmptyDOMElement();
  });
});
