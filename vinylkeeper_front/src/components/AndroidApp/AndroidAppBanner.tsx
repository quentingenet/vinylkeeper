import { useEffect, useState } from "react";
import { Box, Button, Paper, Typography } from "@mui/material";
import { useLocation } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { useUserContext } from "@contexts/UserContext";
import { EGlobalUrls } from "@utils/GlobalUrls";
import {
  isAndroidAppInstalled,
  isAndroidBrowser,
  isBannerSnoozed,
  playStoreUrl,
  snoozeBanner,
} from "@utils/playStore";

// Pages opened to finish something: nothing must distract from it
const EXCLUDED_PATHS: string[] = [
  EGlobalUrls.RESET_PASSWORD,
  EGlobalUrls.CONFIRM_EMAIL,
  EGlobalUrls.DISCOGS_CALLBACK,
];

/** On the site opened in an Android browser, offers the app of Google Play. "Later" hides it for 30 days. */
export default function AndroidAppBanner() {
  const { t } = useTranslation();
  const { pathname } = useLocation();
  const { isUserLoggedIn } = useUserContext();
  const [visible, setVisible] = useState(false);
  const url = playStoreUrl();

  useEffect(() => {
    if (!url || !isAndroidBrowser() || isBannerSnoozed()) return;
    let active = true;
    void isAndroidAppInstalled().then((installed) => {
      if (active && !installed) setVisible(true);
    });
    return () => {
      active = false;
    };
  }, [url]);

  if (!url || !visible || EXCLUDED_PATHS.includes(pathname)) return null;

  const close = () => {
    snoozeBanner();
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
            {t("androidApp.text")}
          </Typography>
        </Box>
      </Box>
      <Box sx={{ display: "flex", justifyContent: "flex-end", gap: 1, mt: 1 }}>
        <Button color="inherit" onClick={close}>
          {t("androidApp.later")}
        </Button>
        <Button variant="contained" href={url} target="_blank" rel="noopener" onClick={close}>
          {t("androidApp.install")}
        </Button>
      </Box>
    </Paper>
  );
}
