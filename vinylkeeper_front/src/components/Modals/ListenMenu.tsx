import AppMenu from "@components/UI/AppMenu";
import AppMenuItem from "@components/UI/AppMenuItem";
import useDetectMobile from "@hooks/useDetectMobile";
import { streamingHref, streamingPlatforms } from "@services/MusicStreamingService";
import { getPlatform, isCapacitorPlatform } from "@utils/CapacitorUtils";
import { openInMusicApp } from "@utils/StreamingLauncher";
import { useTranslation } from "react-i18next";

interface ListenMenuProps {
  anchorEl: HTMLElement | null;
  onClose: () => void;
  /** What to search, already encoded (streamingQuery, trackStreamingQuery) */
  query: string;
}

/** "Listen on Spotify, Deezer, YouTube Music": opens the search of the platform chosen. */
export default function ListenMenu({ anchorEl, onClose, query }: ListenMenuProps) {
  const { t } = useTranslation("records");
  const { isMobile } = useDetectMobile();
  // Intent links are for mobile browsers: the WebView of the native app does not open them, the app
  // asks the system itself, with its own plugin (see openInMusicApp). On iOS the plugin is only for the
  // music apps that need it: the others open from the plain https link, which they declare to iOS
  const userAgent = isCapacitorPlatform() ? "" : navigator.userAgent;
  const platformName = getPlatform();

  return (
    <AppMenu anchorEl={anchorEl} onClose={onClose}>
      {streamingPlatforms.map((platform) => (
        // A real link: phones open the installed app on a tap, not on a script navigation
        <AppMenuItem
          key={platform.name}
          href={streamingHref(platform, query, userAgent)}
          {...(!isMobile && { target: "_blank", rel: "noopener noreferrer" })}
          onClick={(event) => {
            onClose();
            if (platformName !== "android" && !(platformName === "ios" && platform.iosNeedsAppUrl)) return;
            event.preventDefault();
            void openInMusicApp(platform, query);
          }}
          icon={<span>{platform.icon}</span>}
          label={t("streaming.listenOnPlatform", { platform: platform.name })}
        />
      ))}
    </AppMenu>
  );
}
