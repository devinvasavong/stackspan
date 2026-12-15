"use client";

import { Bar, Stage, Window } from "@/components/stageshow-kit";
import { Sidebar } from "./parts";
import "./activity-card.css";

// A still: the run's activity log with the plan revision selected, and the
// planner's recorded reason for it straddling the window's edge.

type Entry = { time: string; text?: string; w?: number; tone?: "ok" | "plan"; selected?: boolean };
const LOG: Entry[] = [
  { time: "14:02", w: 112 },
  { time: "14:04", text: "Migration compatibility passed", tone: "ok" },
  { time: "14:04", text: "Plan revised to revision 2", tone: "plan", selected: true },
  { time: "14:06", text: "Data migration check passed", tone: "ok" },
  { time: "14:07", w: 128 },
  { time: "14:07", w: 96 },
];

export function ActivityCard({ className }: { className?: string }) {
  return (
    <Stage width={560} height={340} compact={{ below: 560, width: 358, height: 356 }} greys="cool" className={`sx ac${className ? ` ${className}` : ""}`}>
      {(_s, _rect, layout) => (
        <>
          <Window className="ac-window" title="Runs" sidebar={layout === "compact" ? undefined : <Sidebar current="Runs" />} sidebarWidth={140}>
            <div className="ac-main">
              <div className="ac-title-line">
                <span className="sx-run-title">Activity</span>
              </div>
              <ol className="ac-log">
                {LOG.map((e, i) => (
                  <li key={i} className="ac-entry" data-selected={e.selected || undefined}>
                    <span className="ac-time">{e.time}</span>
                    <span className="ac-dot" data-tone={e.tone} />
                    {e.text ? <span className="ac-text">{e.text}</span> : <Bar w={e.w!} h={5} tone={2} />}
                  </li>
                ))}
              </ol>
            </div>
          </Window>

          <section className="ac-reason">
            <span className="ac-r-title">Why the plan changed</span>
            <p className="ac-r-text">
              The migration check dropped <span className="sx-mono">legacy_newsletter.email</span>. The data migration check applies it to production-shaped rows.
            </p>
          </section>
        </>
      )}
    </Stage>
  );
}
