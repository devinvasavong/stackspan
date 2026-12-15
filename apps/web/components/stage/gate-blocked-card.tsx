"use client";

import { Badge, Button, Stage, Window } from "@/components/stageshow-kit";
import { CheckRow, Sidebar } from "./parts";
import "./gate-blocked-card.css";

// A still: a run blocked by its dependency scan. The release gate's card
// straddles the window over the sidebar, with Approve unavailable.

export function GateBlockedCard({ className }: { className?: string }) {
  return (
    <Stage width={560} height={340} compact={{ below: 560, width: 358, height: 356 }} greys="cool" className={`sx gb${className ? ` ${className}` : ""}`}>
      {(_s, _rect, layout) => (
        <>
          <Window className="gb-window" title="Runs" sidebar={layout === "compact" ? undefined : <Sidebar current="Runs" />} sidebarWidth={140}>
            <div className="gb-main">
              <div className="gb-title-line">
                <span className="sx-run-title">#3 Pin lodash 4.17.20</span>
                <Badge tone="danger" dot>
                  Blocked
                </Badge>
              </div>
              <div className="gb-list">
                <CheckRow name="Build" state="passed" meta="41s" />
                <CheckRow name="Unit tests" state="passed" meta="1m 09s" />
                <CheckRow name="Dependency scan" state="failed" meta="High" className="gb-failed" />
                <CheckRow name={84} state="queued" />
                <CheckRow name={64} state="queued" />
              </div>
            </div>
          </Window>

          <section className="gb-gate">
            <span className="gb-gate-title">Release gate</span>
            <span className="gb-reason">
              <span className="sx-mono">lodash</span> 4.17.20 · high severity
            </span>
            <Button size="small" className="gb-approve" aria-disabled="true">
              Approve
            </Button>
          </section>
        </>
      )}
    </Stage>
  );
}
