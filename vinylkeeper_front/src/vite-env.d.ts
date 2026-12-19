/// <reference types="vite/client" />

/** Version of the app, set at build time by vite.config.ts (versionName of the Android app) */
declare const __APP_VERSION__: string;

interface ImportMetaEnv {
  readonly VITE_API_VK_URL: string;
  readonly VITE_DISCOGS_API_URL: string;
  readonly VITE_API_DEEZER_URL: string;
  readonly VITE_MB_API: string;
  readonly VITE_SPOTIFY_WEB_URL: string;
  readonly VITE_DEEZER_WEB_URL: string;
  readonly VITE_YOUTUBE_MUSIC_URL: string;
  // Page of the Android app on Google Play; without it the site does not offer the app
  readonly VITE_PLAY_STORE_URL?: string;
  // Links of the music apps, for the Android app only (.env.mobile)
  readonly VITE_SPOTIFY_MOBILE_URL?: string;
  readonly VITE_DEEZER_MOBILE_URL?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}
