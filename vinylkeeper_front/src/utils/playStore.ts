import { getPlatform } from "./CapacitorUtils";
import { logger } from "./logger";
import { APP_OPEN_HOST, IOS_APP_SCHEME, openablePage } from "./NativeLinks";

const PACKAGE_NAME = "org.vinylkeeper.app";
const HIDDEN_UNTIL_KEY = "android_app_banner_hidden_until";
// Written by the first version of the banner: the date of "Later", 30 days
const LEGACY_SNOOZE_KEY = "android_app_banner_snoozed_at";
const DAY_MS = 24 * 60 * 60 * 1000;
export const LATER_DAYS = 30;
// Google Play was opened: the install is likely, or not wanted
export const AFTER_INSTALL_DAYS = 90;

interface RelatedApplication {
  platform: string;
  id?: string;
}
type NavigatorWithRelatedApps = Navigator & {
  getInstalledRelatedApps?: () => Promise<RelatedApplication[]>;
};

/** The page of the Android app on Google Play. Not set: the site does not mention the app. */
export const playStoreUrl = (): string | undefined => import.meta.env.VITE_PLAY_STORE_URL || undefined;

export const isAndroidBrowser = (): boolean =>
  getPlatform() === "web" && /android/i.test(navigator.userAgent);

// iPadOS shows itself as a Mac: only its touch screen tells it apart
export const isIosBrowser = (): boolean =>
  getPlatform() === "web" &&
  (/iphone|ipad|ipod/i.test(navigator.userAgent) ||
    (/macintosh/i.test(navigator.userAgent) && navigator.maxTouchPoints > 1));

/** Chrome only, and only once the installed app declares the site (asset_statements). False when unknown. */
export async function isAndroidAppInstalled(): Promise<boolean> {
  try {
    const apps = (await (navigator as NavigatorWithRelatedApps).getInstalledRelatedApps?.()) ?? [];
    return apps.some((app) => app.platform === "play" && app.id === PACKAGE_NAME);
  } catch (error) {
    logger.warn("Installed apps not readable:", error);
    return false;
  }
}

// The storage can be refused by the browser (private browsing, blocked site data)
export function isBannerSnoozed(): boolean {
  try {
    const legacyUntil = Number(localStorage.getItem(LEGACY_SNOOZE_KEY) ?? 0) + LATER_DAYS * DAY_MS;
    const until = Math.max(Number(localStorage.getItem(HIDDEN_UNTIL_KEY) ?? 0), legacyUntil);
    return Date.now() < until;
  } catch {
    return false;
  }
}

export function snoozeBanner(days: number): void {
  try {
    localStorage.setItem(HIDDEN_UNTIL_KEY, String(Date.now() + days * DAY_MS));
  } catch (error) {
    logger.warn("Banner choice not saved:", error);
  }
}

/**
 * Opens the page in the installed app (Chrome intent, sent to its package only). Google Play takes over if the
 * app is gone. Null on a page the app must not open, such as the reset of a password.
 */
export function appOpenUrl(pathname: string, fallbackUrl: string): string | null {
  const path = openablePage(pathname);
  if (!path) return null;
  return (
    `intent://${APP_OPEN_HOST}${path}#Intent;scheme=${IOS_APP_SCHEME};package=${PACKAGE_NAME};` +
    `S.browser_fallback_url=${encodeURIComponent(fallbackUrl)};end`
  );
}
