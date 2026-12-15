"use client";

import { Badge, Bar, Button, Check, Roll, Stage, States, Window, type Act } from "@/components/stageshow-kit";
import { Sidebar } from "./parts";
import "./approve-demo.css";

// A maintainer approves a run that has passed its gate. The button confirms on
// itself, the run's status rolls to Release-ready, and the signed manifest it
// produced comes forward, stored in the evidence bucket.

type S = { approve: "idle" | "busy" | "done"; ready: boolean; manifest: boolean };
const START: S = { approve: "idle", ready: false, manifest: false };
const END: S = { approve: "done", ready: true, manifest: true };
const REST = { wide: { x: 640, y: 330 }, compact: { x: 300, y: 330 } };

const script = async (a: Act<S>) => {
  await a.wait(900);
  await a.move({ at: "approve", x: 0.82, y: 0.7 });
  await a.wait(350);
  a.mark("approve");
  await a.click();
  a.put({ approve: "busy" });
  await a.wait(1100);
  a.put({ approve: "done" });
  await a.wait(500);
  a.mark("ready");
  a.put({ ready: true });
  await a.wait(700);
  a.mark("manifest");
  a.put({ manifest: true });
  await a.move("rest-after");
};

export function ApproveDemo({ className }: { className?: string }) {
  return (
    <Stage<S>
      width={720}
      height={400}
      compact={{ below: 600, width: 358, height: 440 }}
      initial={START}
      poster={END}
      script={script}
      play="once"
      cursor={{ at: REST }}
      greys="cool"
      className={`sx ap${className ? ` ${className}` : ""}`}
    >
      {(s, _rect, layout) => {
        const compact = layout === "compact";
        return (
          <>
            <Window className="ap-window" title="Runs" sidebar={compact ? undefined : <Sidebar current="Runs" />} sidebarWidth={156}>
              <div className="ap-page">
                <header className="ap-head">
                  <div className="ap-title-line">
                    <span className="sx-run-title">#2 Record order currency</span>
                    <Badge tone={s.ready ? "success" : "warning"} dot>
                      <Roll variant="fade">{s.ready ? "Release-ready" : "Awaiting approval"}</Roll>
                    </Badge>
                  </div>
                  <span className="sx-run-sub ap-sub">
                    <span className="sx-mono">stackspan-demo</span> · pull request #2
                  </span>
                </header>

                <section className="ap-gate">
                  <div className="ap-gate-head">
                    <span className="ap-gate-title">Release gate</span>
                  </div>
                  <div className="ap-gate-row ap-early">
                    <span className="sx-label">Policy</span>
                    <span className="ap-value">
                      <Check on size={14} /> Version 3 satisfied
                    </span>
                  </div>
                  <div className="ap-gate-row ap-early">
                    <span className="sx-label">Plan</span>
                    <span className="ap-value">Revision 2 · 7 checks passed</span>
                  </div>
                  <div className="ap-gate-row">
                    <span className="sx-label">Approval</span>
                    <span className="ap-value">
                      <Roll variant="fade">{s.approve === "done" ? "Approved by maintainer" : "Maintainer required"}</Roll>
                    </span>
                  </div>
                  <div className="ap-actions">
                    <Button variant={s.approve === "idle" ? "primary" : "secondary"} data-target="approve" className="ap-approve" data-done={s.approve === "done" || undefined}>
                      <States
                        value={s.approve}
                        states={{
                          idle: "Approve release",
                          busy: (
                            <span className="ap-state">
                              <Check on={false} pending size={14} /> Approving
                            </span>
                          ),
                          done: (
                            <span className="ap-state">
                              <Check on size={14} /> Approved
                            </span>
                          ),
                        }}
                      />
                    </Button>
                    <Bar w={56} h={24} r={6} tone={1} />
                  </div>
                </section>

                <div className="ap-filler" aria-hidden="true">
                  {[148, 112, 132].map((w, i) => (
                    <div key={i} className="ap-filler-row">
                      <Bar w={14} h={14} r={7} tone={2} />
                      <Bar w={w} h={5} tone={2} />
                    </div>
                  ))}
                </div>
              </div>
            </Window>

            <section className="ap-manifest" data-in={s.manifest || undefined}>
              <span className="ap-m-title">Release manifest</span>
              <span className="ap-m-digest sx-mono">sha256:4be1c0…9c07</span>
              <div className="ap-m-row">
                <span className="sx-label">Stored in</span>
                <span className="ap-m-store">S3 evidence bucket</span>
              </div>
              <div className="ap-m-row">
                <span className="sx-label">Binds</span>
                <span className="ap-m-store">Revision 2, policy v3</span>
              </div>
            </section>

            <span className="ap-rest" data-target="rest-after" aria-hidden="true" />
          </>
        );
      }}
    </Stage>
  );
}
