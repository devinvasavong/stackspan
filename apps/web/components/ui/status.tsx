import type { Tone } from "@/lib/status";
import { IconCheck, IconMinus, IconX } from "../icons";

/** Status glyph. Color is never the only cue: render it next to a label, or pass `label`. */
export function StatusIcon({ tone, label }: { tone: Tone; label?: string }) {
  let glyph = null;
  if (tone === "success") glyph = <IconCheck size={11} strokeWidth={3} />;
  else if (tone === "danger") glyph = <IconX size={11} strokeWidth={3} />;
  else if (tone === "neutral") glyph = <IconMinus size={11} strokeWidth={3} />;
  return (
    <span
      className={`status-icon tone-${tone}`}
      role={label ? "img" : undefined}
      aria-label={label}
      aria-hidden={label ? undefined : true}
    >
      {glyph}
    </span>
  );
}

/** Icon plus a colored label. Use this wherever a status is shown as text. */
export function Status({ tone, label }: { tone: Tone; label: string }) {
  return (
    <span className={`status tone-${tone}`}>
      <StatusIcon tone={tone} />
      <span>{label}</span>
    </span>
  );
}

/** Small neutral or accent label. */
export function Badge({ children, variant = "neutral" }: { children: React.ReactNode; variant?: "neutral" | "accent" | "outline" }) {
  return <span className={`badge badge-${variant}`}>{children}</span>;
}
