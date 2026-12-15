"use client";

import { Bar, Check } from "@/components/stageshow-kit";
import "./stackspan-look.css";

const NAV = ["Overview", "Runs", "Audit log"];
const RELEASE = ["Policy", "Tool catalog", "Previews"];
const ORDER = [...NAV, ...RELEASE];

/** Stackspan's sidebar: the real brand and nav down to `current`, which is
 * marked; everything below it is filler, so a satellite can cover it. */
export function Sidebar({ current, filler = 1 }: { current: string; filler?: number }) {
  const last = ORDER.indexOf(current);
  const item = (label: string) => {
    const on = label === current;
    const real = ORDER.indexOf(label) <= last;
    return (
      <div key={label} className="sx-nav" data-on={on || undefined}>
        <Bar w={12} h={12} r={3} tone={on ? 4 : real ? 3 : 2} />
        {real ? label : <Bar w={label.length * 6} h={5} tone={2} />}
      </div>
    );
  };
  return (
    <div className="sx-side">
      <div className="sx-brand">
        <span className="sx-brand-mark" aria-hidden="true">
          <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.75" strokeLinecap="round" strokeLinejoin="round">
            <path d="M5 19 12 5l7 14M8.5 13h7" />
          </svg>
        </span>
        Stackspan
      </div>
      {NAV.map(item)}
      <div className="sx-nav-gap" />
      {RELEASE.map(item)}
      <div className="sx-nav-gap" />
      {Array.from({ length: filler }, (_, i) => (
        <div key={i} className="sx-nav">
          <Bar w={12} h={12} r={3} tone={2} />
          <Bar w={[64, 48, 72, 56][i % 4]} h={5} tone={2} />
        </div>
      ))}
    </div>
  );
}

export type CheckState = "passed" | "running" | "failed" | "queued";

/** One check in a plan. A name of `number` draws filler at that width. */
export function CheckRow({ name, state, meta, className, ...rest }: { name: React.ReactNode; state: CheckState; meta?: React.ReactNode; className?: string } & Record<`data-${string}`, unknown>) {
  return (
    <div {...rest} className={`sx-check${className ? ` ${className}` : ""}`} data-state={state}>
      {state === "failed" ? (
        <span className="sx-fail" aria-hidden="true">
          <svg width="8" height="8" viewBox="0 0 10 10" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round">
            <path d="M2.5 2.5l5 5M7.5 2.5l-5 5" />
          </svg>
        </span>
      ) : (
        <Check on={state === "passed"} pending={state === "running"} size={16} />
      )}
      {typeof name === "number" ? <Bar w={name} tone={3} /> : <span className="sx-check-name">{name}</span>}
      {meta === undefined ? <Bar w={22} h={5} tone={2} /> : <span className="sx-check-meta">{meta}</span>}
    </div>
  );
}
