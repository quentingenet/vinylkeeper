import AndroidIcon from "@mui/icons-material/Android";
import PhoneIphoneIcon from "@mui/icons-material/PhoneIphone";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { getPlatform } from "@utils/CapacitorUtils";
import { isAndroidBrowser, isIosBrowser, playStoreUrl } from "@utils/playStore";
import styles from "../../styles/pages/Landpage.module.scss";

/**
 * The mobile apps, under the links of the landing page: Google Play on an Android phone, the iPhone app
 * to come on an iPhone or iPad. Not shown on a computer, nor inside the apps.
 */
// Shown once with a delay: the landing page draws them again when a form closes
let seen = false;

export default function MobileAppLinks() {
  const { t } = useTranslation("landing");
  const [seenBefore] = useState(() => seen);
  useEffect(() => {
    seen = true;
  }, []);
  if (getPlatform() !== "web") return null;
  const url = isAndroidBrowser() ? playStoreUrl() : undefined;
  const showIphone = isIosBrowser();
  if (!url && !showIphone) return null;

  return (
    <div className={`${styles.mobileApps} ${seenBefore ? styles.mobileAppsSeen : ""}`}>
      {url && (
        <a
          href={url}
          target="_blank"
          rel="noopener"
          className={styles.storeLink}
          aria-label={t("apps.googlePlayLabel")}
        >
          <AndroidIcon className={styles.storeIcon} aria-hidden />
          <span className={styles.storeText}>
            <span className={styles.storeCaption}>{t("apps.googlePlayCaption")}</span>
            <span className={styles.storeName}>Google Play</span>
          </span>
        </a>
      )}
      {showIphone && (
        <span
          className={`${styles.storeLink} ${styles.storeLinkSoon}`}
          aria-label={t("apps.iphoneLabel")}
        >
          <PhoneIphoneIcon className={styles.storeIcon} aria-hidden />
          <span className={styles.storeText}>
            <span className={styles.storeCaption}>{t("apps.appStoreCaption")}</span>
            <span className={styles.storeName}>App Store</span>
          </span>
          <span className={styles.soonRibbon} aria-hidden>
            {t("apps.comingSoon")}
          </span>
        </span>
      )}
    </div>
  );
}
