"use client";

import { useTheme, type ThemePreference } from "@/lib/theme";
import { IconMoon, IconSun } from "../icons";

/** Top bar button: switches between light and dark. */
export function ThemeToggle() {
  const { theme, setPreference } = useTheme();
  const next = theme === "dark" ? "light" : "dark";
  return (
    <button className="icon-button" type="button" aria-label={`Switch to ${next} theme`} onClick={() => setPreference(next)}>
      {theme === "dark" ? <IconSun size={16} /> : <IconMoon size={16} />}
    </button>
  );
}

/** Settings field: System, Light or Dark. */
export function ThemeSelect({ id }: { id: string }) {
  const { preference, setPreference } = useTheme();
  return (
    <select
      className="select"
      id={id}
      name="theme"
      value={preference}
      onChange={(event) => setPreference(event.target.value as ThemePreference)}
    >
      <option value="system">Match system</option>
      <option value="light">Light</option>
      <option value="dark">Dark</option>
    </select>
  );
}
