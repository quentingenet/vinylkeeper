import { Box, Button, Card, CardContent, Typography } from "@mui/material";
import { Android, StarRate } from "@mui/icons-material";
import { useTranslation } from "react-i18next";
import { openStorePage } from "@utils/appReview";
import { getPlatform } from "@utils/CapacitorUtils";
import { playStoreUrl } from "@utils/playStore";

/**
 * On the site: the Android app exists. In the Android app: rate it on Google Play.
 * Nothing in the iOS app: Apple refuses apps that mention another platform.
 */
export default function AndroidAppSection() {
  const { t } = useTranslation("settingsUsersVk");
  const platform = getPlatform();
  const inApp = platform === "android";
  const url = platform === "web" ? playStoreUrl() : undefined;

  if (!inApp && !url) return null;

  const Icon = inApp ? StarRate : Android;
  return (
    <Card sx={{ mb: 4 }}>
      <CardContent>
        <Box sx={{ display: "flex", alignItems: "center", mb: 2 }}>
          <Icon sx={{ color: "primary.main", mr: 1 }} />
          <Typography variant="h6">{t(inApp ? "rateApp.title" : "androidApp.title")}</Typography>
        </Box>
        <Typography variant="body2" sx={{ color: "text.secondary", mb: 2 }}>
          {t(inApp ? "rateApp.description" : "androidApp.description")}
        </Typography>
        {url ? (
          <Button variant="contained" href={url} target="_blank" rel="noopener">
            {t("androidApp.button")}
          </Button>
        ) : (
          <Button variant="contained" onClick={() => void openStorePage()}>
            {t("rateApp.button")}
          </Button>
        )}
      </CardContent>
    </Card>
  );
}
