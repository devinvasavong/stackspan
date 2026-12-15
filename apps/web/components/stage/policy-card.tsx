"use client";

import { Badge, Bar, Stage, Window } from "@/components/stageshow-kit";
import { Sidebar } from "./parts";
import "./policy-card.css";

// A still: the release policy the planner must satisfy. Checks every run
// needs, a rule that adds one when the schema changes, and who approves.

const ALWAYS = ["Build", "Unit tests", "Dependency scan"];

export function PolicyCard({ className }: { className?: string }) {
  return (
    <Stage width={560} height={340} compact={{ below: 560, width: 358, height: 356 }} greys="cool" className={`sx pc${className ? ` ${className}` : ""}`}>
      {(_s, _rect, layout) => (
        <>
          <Window className="pc-window" title="Policy" sidebar={layout === "compact" ? undefined : <Sidebar current="Policy" />} sidebarWidth={140}>
            <div className="pc-main">
              <div className="pc-title-line">
                <span className="sx-run-title">Release policy</span>
                <Badge tone="neutral">Version 3</Badge>
              </div>
              <div className="pc-section">
                <span className="sx-label">Always required</span>
                <div className="pc-chips">
                  {ALWAYS.map((name) => (
                    <span key={name} className="pc-chip">
                      {name}
                    </span>
                  ))}
                </div>
              </div>
              <div className="pc-section">
                <span className="sx-label">When the database schema changes</span>
                <div className="pc-chips">
                  <span className="pc-chip" data-rule>
                    Migration compatibility
                  </span>
                </div>
              </div>
              <div className="pc-section">
                <Bar w={72} h={5} tone={2} />
                <div className="pc-chips">
                  <Bar w={88} h={22} r={6} tone={1} />
                  <Bar w={64} h={22} r={6} tone={1} />
                </div>
              </div>
            </div>
          </Window>

          <section className="pc-approval">
            <span className="pc-ap-title">Approval</span>
            <div className="pc-ap-row">
              <span className="sx-label">Approver</span>
              <span className="pc-ap-value">Maintainer</span>
            </div>
          </section>
        </>
      )}
    </Stage>
  );
}
