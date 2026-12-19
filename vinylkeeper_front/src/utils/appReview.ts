import { AppReview } from "@capawesome/capacitor-app-review";
import { getPlatform } from "./CapacitorUtils";
import { logger } from "./logger";

const STORAGE_KEY = "app_review";
const MIN_DAYS_USED = 5;
const MIN_RECORDS_ADDED = 10;
const ASK_AGAIN_MS = 90 * 24 * 60 * 60 * 1000;
// The "added" message stays 1.5 s before the dialog closes: the review card comes after it
const ASK_DELAY_MS = 2000;

interface ReviewProgress {
  daysUsed: number;
  lastDay: string;
  recordsAdded: number;
  askedAt: number;
}

const EMPTY: ReviewProgress = { daysUsed: 0, lastDay: "", recordsAdded: 0, askedAt: 0 };

function read(): ReviewProgress {
  try {
    return { ...EMPTY, ...(JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "{}") as Partial<ReviewProgress>) };
  } catch {
    return EMPTY;
  }
}

function write(progress: ReviewProgress): boolean {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(progress));
    return true;
  } catch (error) {
    logger.warn("Review progress not saved:", error);
    return false;
  }
}

/** Counts the days the Android app is used on, kept on the device only. */
export function recordAppUse(): void {
  if (getPlatform() !== "android") return;
  const progress = read();
  const today = new Date().toDateString();
  if (progress.lastDay !== today) write({ ...progress, lastDay: today, daysUsed: progress.daysUsed + 1 });
}

/**
 * After a record was added in the Android app: asks Google Play for its review card once the member knows the app.
 * Google Play decides whether the card is shown and never tells. Its rules forbid any question of ours before it.
 */
export function recordAddedInApp(): void {
  if (getPlatform() !== "android") return;
  // The app can stay open in the background for days without a new launch
  recordAppUse();
  const progress = read();
  const next = { ...progress, recordsAdded: progress.recordsAdded + 1 };
  const isDue =
    next.daysUsed >= MIN_DAYS_USED &&
    next.recordsAdded >= MIN_RECORDS_ADDED &&
    Date.now() - next.askedAt >= ASK_AGAIN_MS;

  // Without a saved date, the card would be asked for at every record
  if (!write(isDue ? { ...next, askedAt: Date.now() } : next) || !isDue) return;
  setTimeout(() => {
    AppReview.requestReview().catch((error: unknown) => logger.warn("Review card not shown:", error));
  }, ASK_DELAY_MS);
}

/** "Rate the app": the Google Play page, always available, unlike the review card and its quota. */
export async function openStorePage(): Promise<void> {
  try {
    await AppReview.openAppStore({ androidStorePackageName: "com.android.vending" });
  } catch (error) {
    logger.error("Google Play not opened:", error);
  }
}
