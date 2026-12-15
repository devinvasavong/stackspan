"use client";

import { Badge, Bar, Collapse, Connector, Roll, Stage, Window, type Act } from "@/components/stageshow-kit";
import { CheckRow, Sidebar } from "./parts";
import "./replan-demo.css";

// The run page re-planning itself. The migration check reports a dropped
// column, its evidence comes forward, and the plan gains a data migration
// check at revision 2. No cursor: the system acts, so nothing is clicked.

type S = { migration: boolean; evidence: boolean; line: boolean; added: boolean; data: boolean; awaiting: boolean };
const START: S = { migration: false, evidence: false, line: false, added: false, data: false, awaiting: false };
const END: S = { migration: true, evidence: true, line: true, added: true, data: true, awaiting: true };

const script = async (a: Act<S>) => {
  await a.wait(900);
  a.mark("migration");
  a.put({ migration: true });
  await a.wait(900);
  a.mark("evidence");
  a.put({ evidence: true });
  await a.wait(1600);
  a.mark("replan");
  a.put({ added: true });
  await a.wait(1200);
  a.put({ line: true });
  await a.wait(1600);
  a.mark("data");
  a.put({ data: true });
  await a.wait(900);
  a.mark("awaiting");
  a.put({ awaiting: true });
};

export function ReplanDemo({ className }: { className?: string }) {
  return (
    <Stage<S>
      width={720}
      height={400}
      compact={{ below: 600, width: 358, height: 388 }}
      initial={START}
      poster={END}
      script={script}
      play="once"
      greys="cool"
      className={`sx rp${className ? ` ${className}` : ""}`}
    >
      {(s, rect, layout) => {
        const compact = layout === "compact";
        const card = rect("evidence");
        const row = rect("added");
        return (
          <>
            <Window className="rp-window" title="Runs" sidebar={compact ? undefined : <Sidebar current="Runs" />} sidebarWidth={156}>
              <div className="rp-page">
                <div className="rp-main">
                  <header className="rp-head">
                    <div className="rp-title-line">
                      <span className="sx-run-title">#2 Record order currency</span>
                      <Badge tone={s.awaiting ? "warning" : "accent"} dot className="rp-status">
                        <Roll variant="fade">{s.awaiting ? "Awaiting approval" : "Executing"}</Roll>
                      </Badge>
                    </div>
                    <span className="sx-run-sub rp-sub">
                      <span className="sx-mono">stackspan-demo</span> · pull request #2
                    </span>
                  </header>

                  <div className="rp-plan-head">
                    <span className="rp-plan-label">Plan</span>
                    <span className="sx-label">
                      Revision <Roll>{s.added ? "2" : "1"}</Roll>
                    </span>
                  </div>

                  <CheckRow name="Build" state="passed" meta="38s" className="rp-early" />
                  <CheckRow name="Unit tests" state="passed" meta="1m 12s" className="rp-early" />
                  <CheckRow name="Dependency scan" state="passed" meta="21s" />
                  <CheckRow name="Migration compatibility" state={s.migration ? "passed" : "running"} meta={<Roll variant="fade">{s.migration ? "44s" : "Running"}</Roll>} />
                  <Collapse open={s.added}>
                    <CheckRow
                      data-target="added"
                      className="rp-added"
                      name={
                        <>
                          Data migration check <span className="rp-new">Added</span>
                        </>
                      }
                      state={s.data ? "passed" : "running"}
                      meta={<Roll variant="fade">{s.data ? "1m 03s" : "Running"}</Roll>}
                    />
                  </Collapse>
                  <CheckRow name={96} state="queued" />
                  <CheckRow name={72} state="queued" className="rp-early" />
                </div>
                {!compact && (
                  <aside className="rp-rail" aria-hidden="true">
                    {[64, 88, 52, 76].map((w, i) => (
                      <div key={i} className="rp-rail-row">
                        <Bar w={40} h={5} tone={2} />
                        <Bar w={w} h={5} tone={3} />
                      </div>
                    ))}
                  </aside>
                )}
              </div>
            </Window>

            <section className="rp-evidence" data-target="evidence" data-in={s.evidence || undefined}>
              <span className="sx-label">Migration compatibility</span>
              <span className="rp-ev-title">Dropped column</span>
              <span className="rp-ev-value sx-mono">legacy_newsletter.email</span>
              <Bar w={120} h={5} tone={2} className="rp-ev-filler" />
              <Bar w={88} h={5} tone={2} className="rp-ev-filler" />
            </section>

            {card.width > 0 && row.width > 0 && (
              <Connector
                show={s.line && !compact}
                route={compact ? "v" : "h"}
                from={compact ? { x: card.x + 40, y: card.y - 6 } : { x: card.x + card.width + 6, y: card.y + 30 }}
                to={compact ? { x: row.x + 8, y: row.y + row.height + 4 } : { x: row.x - 8, y: row.y + row.height / 2 }}
              />
            )}
          </>
        );
      }}
    </Stage>
  );
}
