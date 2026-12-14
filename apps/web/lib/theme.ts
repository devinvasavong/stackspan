"use client";

import { useSyncExternalStore } from "react";
import { THEME_EVENT, THEME_STORAGE_KEY } from "./theme-script";

export type ThemePreference = "system" | "light" | "dark";
export type Theme = "light" | "dark";

const STORAGE_KEY = THEME_STORAGE_KEY;
const EVENT = THEME_EVENT;

export function setThemePreference(preference: ThemePreference) {
  try {
    if (preference === "system") localStorage.removeItem(STORAGE_KEY);
    else localStorage.setItem(STORAGE_KEY, preference);
  } catch {
    // Storage unavailable: the choice lasts for this page only.
  }
  const apply = (window as unknown as { __stackspanApplyTheme?: () => void }).__stackspanApplyTheme;
  if (apply) apply();
}

function subscribe(callback: () => void) {
  window.addEventListener(EVENT, callback);
  return () => window.removeEventListener(EVENT, callback);
}

/** Current resolved theme and saved preference. The server renders as light/system. */
export function useTheme() {
  const theme = useSyncExternalStore(
    subscribe,
    () => (document.documentElement.dataset.theme as Theme) ?? "light",
    () => "light" as Theme,
  );
  const preference = useSyncExternalStore(
    subscribe,
    () => (document.documentElement.dataset.themePreference as ThemePreference) ?? "system",
    () => "system" as ThemePreference,
  );
  return { theme, preference, setPreference: setThemePreference };
}
