import { useCallback, useEffect, useRef, useState } from "react";
import { Box, Button, CircularProgress, Snackbar } from "@mui/material";
import { App as CapacitorApp } from "@capacitor/app";
import {
  AppUpdate,
  AppUpdateAvailability,
  AppUpdateResultCode,
  FlexibleUpdateInstallStatus,
} from "@capawesome/capacitor-app-update";
import { getPlatform } from "@utils/CapacitorUtils";
import { logger } from "@utils/logger";
import { useTranslation } from "react-i18next";

type Step = "idle" | "available" | "downloading" | "ready" | "installing";

// While downloading, Google Play only pushes progress to the session that started the update: polling also covers
// an app restarted mid-download
const PROGRESS_POLL_MS = 4000;

// Without news of the update for that long, a way out is offered. The polling goes on: a slow download still ends
// with the restart.
const STALL_MS = 30_000;

const IN_PROGRESS_STATUSES = [
  FlexibleUpdateInstallStatus.PENDING,
  FlexibleUpdateInstallStatus.DOWNLOADING,
  FlexibleUpdateInstallStatus.INSTALLING,
];

const FAILED_STATUSES = [FlexibleUpdateInstallStatus.FAILED, FlexibleUpdateInstallStatus.CANCELED];

function UpdateMessage({ text }: { text: string }) {
  return (
    <Box component="span" sx={{ display: "flex", alignItems: "center", gap: 1.5 }}>
      <CircularProgress size={18} color="inherit" aria-hidden />
      {text}
    </Box>
  );
}

/**
 * In the Android app, offers the update published on Google Play: a flexible update, which downloads in the
 * background while the app stays usable, then asks to restart. Asked once per launch (closing the message is
 * "later"). An update that fails or stops moving can be finished on Google Play. Renders nothing in a browser or on iOS, and nothing for an app that was not installed from the Play Store.
 */
export default function NativeUpdatePrompt() {
  const { t } = useTranslation();
  const [step, setStep] = useState<Step>("idle");
  const [progress, setProgress] = useState<number | null>(null);
  // The update failed or gave no news: Google Play is offered instead of an endless spinner
  const [blocked, setBlocked] = useState(false);
  // Changes once the Google Play dialog is accepted: the time spent in it does not count as a stall
  const [accepted, setAccepted] = useState(0);
  // "Later" lasts until the app is started again
  const dismissed = useRef(false);
  // Set once the update is accepted: Google Play can still report "update available" for a few seconds after its
  // dialog closes, which must not bring the offer back
  const started = useRef(false);

  const check = useCallback(async () => {
    try {
      const info = await AppUpdate.getAppUpdateInfo();
      const status = info.installStatus;
      if (status === FlexibleUpdateInstallStatus.DOWNLOADED) {
        started.current = true;
        setBlocked(false);
        setStep("ready");
      } else if (
        (status !== undefined && IN_PROGRESS_STATUSES.includes(status)) ||
        info.updateAvailability === AppUpdateAvailability.UPDATE_IN_PROGRESS
      ) {
        if (dismissed.current) return;
        started.current = true;
        setStep((current) => (current === "installing" ? current : "downloading"));
      } else if (started.current && status !== undefined && FAILED_STATUSES.includes(status)) {
        setBlocked(true);
      } else if (started.current) {
        // Accepted but not reported yet: keep showing the progress
      } else if (
        !dismissed.current &&
        info.updateAvailability === AppUpdateAvailability.UPDATE_AVAILABLE &&
        info.flexibleUpdateAllowed
      ) {
        setStep("available");
      }
    } catch (error) {
      // Not installed from the Play Store (APK of a test, for instance): no update to offer
      logger.warn("App update check skipped:", error);
    }
  }, []);

  useEffect(() => {
    // In-app updates are a feature of Google Play: an iPhone app cannot download its own update, so on iOS the
    // App Store is not asked for nothing at each launch (a link to the App Store page can come once it is published)
    if (getPlatform() !== "android") return;
    let active = true;
    const safeCheck = () => {
      if (active) void check();
    };

    safeCheck();
    const resumed = CapacitorApp.addListener("resume", safeCheck);
    const state = AppUpdate.addListener(
      "onFlexibleUpdateStateChange",
      ({ installStatus, bytesDownloaded, totalBytesToDownload }) => {
        if (!active) return;
        if (installStatus === FlexibleUpdateInstallStatus.DOWNLOADED) {
          setBlocked(false);
          setStep("ready");
        } else if (installStatus === FlexibleUpdateInstallStatus.FAILED) {
          setBlocked(true);
        } else if (installStatus === FlexibleUpdateInstallStatus.CANCELED) {
          // Stopped by the user from the notification: same as "later"
          started.current = false;
          dismissed.current = true;
          setBlocked(false);
          setStep("idle");
        } else if (installStatus === FlexibleUpdateInstallStatus.DOWNLOADING) {
          setStep("downloading");
          if (bytesDownloaded !== undefined && totalBytesToDownload) {
            setProgress(Math.floor((bytesDownloaded / totalBytesToDownload) * 100));
          }
        }
      },
    );

    return () => {
      active = false;
      void resumed.then((handle) => handle.remove());
      void state.then((handle) => handle.remove());
    };
  }, [check]);

  useEffect(() => {
    if (step !== "downloading") return;
    const timer = setInterval(() => void check(), PROGRESS_POLL_MS);
    return () => clearInterval(timer);
  }, [step, check]);

  // Any change of step or progress is news, and starts the wait again
  useEffect(() => {
    if (step !== "downloading" && step !== "installing") return;
    setBlocked(false);
    const timer = setTimeout(() => setBlocked(true), STALL_MS);
    return () => clearTimeout(timer);
  }, [step, progress, accepted]);

  const startUpdate = async () => {
    started.current = true;
    setProgress(null);
    setStep("downloading");
    try {
      const result = await AppUpdate.startFlexibleUpdate();
      if (result.code === AppUpdateResultCode.OK) {
        setAccepted((count) => count + 1);
      } else if (result.code === AppUpdateResultCode.CANCELED) {
        // Closed or refused in the Google Play dialog: same as "later"
        later();
      } else {
        logger.error("Flexible update refused, code", result.code);
        setBlocked(true);
      }
    } catch (error) {
      logger.error("Flexible update failed:", error);
      setBlocked(true);
    }
  };

  const restart = async () => {
    setStep("installing");
    try {
      await AppUpdate.completeFlexibleUpdate();
    } catch (error) {
      logger.error("Update installation failed:", error);
      setStep("ready");
    }
  };

  const later = () => {
    started.current = false;
    dismissed.current = true;
    setBlocked(false);
    setStep("idle");
  };

  const openGooglePlay = async () => {
    try {
      await AppUpdate.openAppStore();
    } catch (error) {
      logger.error("Google Play did not open:", error);
    }
  };

  if (step === "available") {
    return (
      <Snackbar
        open
        message={t("update.available")}
        action={
          <>
            <Button color="inherit" size="small" onClick={later}>
              {t("update.later")}
            </Button>
            <Button
              color="primary"
              size="small"
              onClick={() => void startUpdate()}
            >
              {t("update.update")}
            </Button>
          </>
        }
      />
    );
  }
  if (blocked && (step === "downloading" || step === "installing")) {
    return (
      <Snackbar
        open
        message={t("update.blocked")}
        action={
          <>
            <Button color="inherit" size="small" onClick={later}>
              {t("update.later")}
            </Button>
            <Button color="primary" size="small" onClick={() => void openGooglePlay()}>
              {t("update.openStore")}
            </Button>
          </>
        }
      />
    );
  }
  if (step === "downloading") {
    return (
      <Snackbar
        open
        message={
          <UpdateMessage
            text={progress !== null ? t("update.progressPercent", { percent: progress }) : t("update.progress")}
          />
        }
      />
    );
  }
  if (step === "ready") {
    return (
      <Snackbar
        open
        message={t("update.ready")}
        action={
          <Button color="primary" size="small" onClick={() => void restart()}>
            {t("update.restart")}
          </Button>
        }
      />
    );
  }
  if (step === "installing") {
    return (
      <Snackbar
        open
        message={<UpdateMessage text={t("update.installing")} />}
      />
    );
  }
  return null;
}
