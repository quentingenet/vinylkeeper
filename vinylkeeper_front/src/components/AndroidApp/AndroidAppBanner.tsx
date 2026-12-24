import { useEffect, useState } from "react";
import { Box, Button, Paper, Typography } from "@mui/material";
import { useLocation } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { useUserContext } from "@contexts/UserContext";
import { EGlobalUrls } from "@utils/GlobalUrls";
import {
  AFTER_INSTALL_DAYS,
  appOpenUrl,
  isAndroidAppInstalled,
  isAndroidBrowser,
  isBannerSnoozed,
  LATER_DAYS,
  playStoreUrl,
  snoozeBanner,
} from "@utils/playStore";

// Pages opened to finish something: nothing must distract from it
const EXCLUDED_PATHS: string[] = [
  EGlobalUrls.RESET_PASSWORD,
  EGlobalUrls.CONFIRM_EMAIL,
  EGlobalUrls.DISCOGS_CALLBACK,
];

// The pages a visitor opens without the landing page, which has its own link to Google Play
const isVisitorPage = (pathname: string) =>
  pathname === EGlobalUrls.ATLAS ||
  pathname === EGlobalUrls.TERMS ||
  pathname.startsWith(EGlobalUrls.SHARED_COLLECTION.replace(":token", ""));

/**
 * On the site opened in an Android browser, offers the app of Google Play, or to open the page in it when
 * Chrome tells it is installed. "Later" and "Open" hide it for 30 days, "Install" for 90.
 */
export default function AndroidAppBanner() {
  const { t } = useTranslation();
  const { pathname } = useLocation();
  const { isUserLoggedIn } = useUserContext();
  const [visible, setVisible] = useState(false);
  const [installed, setInstalled] = useState(false);
  const url = playStoreUrl();

  useEffect(() => {
    if (!url || !isAndroidBrowser() || isBannerSnoozed()) return;
    let active = true;
    void isAndroidAppInstalled().then((isInstalled) => {
      if (!active) return;
      setInstalled(isInstalled);
      setVisible(true);
    });
    return () => {
      active = false;
    };
  }, [url]);

  if (!url || !visible || EXCLUDED_PATHS.includes(pathname)) return null;
  if (!isUserLoggedIn && !isVisitorPage(pathname)) return null;
  // The app installed but the page not one it opens: nothing to offer
  const openUrl = installed ? appOpenUrl(pathname, url) : null;
  if (installed && !openUrl) return null;

  const close = (days: number) => {
    snoozeBanner(days);
    setVisible(false);
  };

  return (
    <Paper
      role="region"
      aria-label={t("androidApp.title")}
      elevation={8}
      sx={{
        position: "fixed",
        left: 12,
        right: 12,
        // Above the "Add a record" button of the members
        bottom: `calc(${isUserLoggedIn ? 88 : 12}px + var(--safe-bottom, 0px))`,
        // Under the dialogs
        zIndex: (theme) => theme.zIndex.fab + 1,
        maxWidth: 480,
        mx: "auto",
        p: 2,
      }}
    >
      <Box sx={{ display: "flex", alignItems: "center", gap: 1.5 }}>
        <Box component="img" src="/favicon-96x96.png" alt="" sx={{ width: 44, height: 44 }} />
        <Box>
          <Typography variant="subtitle1" component="p">
            {t("androidApp.title")}
          </Typography>
          <Typography variant="body2" sx={{ color: "text.secondary" }}>
            {t(openUrl ? "androidApp.installedText" : "androidApp.text")}
          </Typography>
        </Box>
      </Box>
      <Box sx={{ display: "flex", justifyContent: "flex-end", gap: 1, mt: 1 }}>
        <Button color="inherit" onClick={() => close(LATER_DAYS)}>
          {t("androidApp.later")}
        </Button>
        {openUrl ? (
          // Same tab: Chrome hands the intent to the app and the page stays
          <Button variant="contained" href={openUrl} onClick={() => close(LATER_DAYS)}>
            {t("androidApp.open")}
          </Button>
        ) : (
          <Button
            variant="contained"
            href={url}
            target="_blank"
            rel="noopener"
            onClick={() => close(AFTER_INSTALL_DAYS)}
          >
            {t("androidApp.install")}
          </Button>
        )}
      </Box>
    </Paper>
  );
}
