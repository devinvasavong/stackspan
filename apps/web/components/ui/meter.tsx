// Usage rows in the Vercel / Cloudflare style: ring gauge, label, used / max.
// The ring is neutral below 80%, amber from 80% and red at the limit, and the
// state is also spelled out in text so color is never the only cue.

export type UsageItem = { label: string; used: number; max: number; unit?: string };

const R = 6;
const C = 2 * Math.PI * R;

function level(pct: number) {
  if (pct >= 100) return { cls: "usage-full", text: "Limit reached" };
  if (pct >= 80) return { cls: "usage-high", text: "Near limit" };
  return { cls: "", text: "" };
}

export function UsageList({ items, label }: { items: UsageItem[]; label: string }) {
  return (
    <ul className="usage-list" aria-label={label}>
      {items.map((item) => (
        <UsageRow key={item.label} {...item} />
      ))}
    </ul>
  );
}

function UsageRow({ label, used, max, unit }: UsageItem) {
  const pct = Math.min(100, (used / max) * 100);
  const { cls, text } = level(pct);
  const id = `usage-${label.toLowerCase().replace(/[^a-z0-9]+/g, "-")}`;
  const valuetext = `${used} of ${max}${unit ? ` ${unit}` : ""}, ${Math.round(pct)}%${text ? `, ${text.toLowerCase()}` : ""}`;
  return (
    <li className={`usage-row ${cls}`}>
      <span
        className="usage-ring"
        role="meter"
        aria-labelledby={id}
        aria-valuemin={0}
        aria-valuemax={max}
        aria-valuenow={used}
        aria-valuetext={valuetext}
      >
        <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
          <circle cx="8" cy="8" r={R} className="usage-ring-track" />
          <circle cx="8" cy="8" r={R} className="usage-ring-fill" strokeDasharray={`${(pct / 100) * C} ${C}`} transform="rotate(-90 8 8)" />
        </svg>
      </span>
      <span className="usage-label" id={id}>
        {label}
        {text && <span className="usage-state">{text}</span>}
      </span>
      <span className="usage-value">
        {used.toLocaleString("en-US")}
        <span className="usage-max"> / {max.toLocaleString("en-US")}{unit ? ` ${unit}` : ""}</span>
      </span>
    </li>
  );
}
