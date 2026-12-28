import { useEffect, useRef } from "react";
import { App as CapacitorApp } from "@capacitor/app";
import { isCapacitorPlatform } from "@utils/CapacitorUtils";

/**
 * In the Android app, the phone's back button closes what is on top instead of leaving the page.
 * While a listener exists, Capacitor no longer goes back in the history or leaves the app.
 */
export function useNativeBackButton(onBack: () => void, enabled = true) {
  const latest = useRef(onBack);
  useEffect(() => {
    latest.current = onBack;
  });
  useEffect(() => {
    if (!enabled || !isCapacitorPlatform()) return;
    const listener = CapacitorApp.addListener("backButton", () => latest.current());
    return () => {
      void listener.then((handle) => handle.remove());
    };
  }, [enabled]);
}
