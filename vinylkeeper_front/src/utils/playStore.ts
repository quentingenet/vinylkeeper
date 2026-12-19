import { getPlatform } from "./CapacitorUtils";
import { logger } from "./logger";

const PACKAGE_NAME = "org.vinylkeeper.app";
const SNOOZE_KEY = "android_app_banner_snoozed_at";
const SNOOZE_MS = 30 * 24 * 60 * 60 * 1000;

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
    return Date.now() - Number(localStorage.getItem(SNOOZE_KEY) ?? 0) < SNOOZE_MS;
  } catch {
    return false;
  }
}

export function snoozeBanner(): void {
  try {
    localStorage.setItem(SNOOZE_KEY, String(Date.now()));
  } catch (error) {
    logger.warn("Banner choice not saved:", error);
  }
}
