import type { Metadata } from "next";
import Link from "next/link";
import { PageHeader } from "@/components/ui/page-header";
import { Badge, Status } from "@/components/ui/status";
import { routes } from "@/lib/routes";
import { getRun, scenarios } from "@/lib/sample-data";
import { runStatus } from "@/lib/status";

export const metadata: Metadata = { title: "Demo scenarios" };

// Public sandbox (FR-16). Launch will POST /demo/runs; results read GET /demo/runs/:id.
export default function DemoPage() {
  return (
    <>
      <PageHeader
        title="Demo scenarios"
        description="Three prepared changes to a sample storefront, all evaluated under the same release policy. No GitHub account needed."
      />
      <ul className="tile-grid tile-grid-3">
        {scenarios.map((scenario) => {
          const run = getRun(scenario.runId);
          const status = run ? runStatus[run.status] : null;
          return (
            <li className="tile" key={scenario.id}>
              <div className="tile-head">
                <span className="scenario-letter" aria-hidden="true">
                  {scenario.id}
                </span>
                <Badge variant="outline">Sample</Badge>
              </div>
              <h2>
                <span className="visually-hidden">Scenario {scenario.id}: </span>
                {scenario.title}
              </h2>
              <dl className="tile-facts">
                <div>
                  <dt>Change</dt>
                  <dd>{scenario.change}</dd>
                </div>
                <div>
                  <dt>Expected</dt>
                  <dd>{scenario.expected}</dd>
                </div>
                {status && (
                  <div>
                    <dt>Last result</dt>
                    <dd>
                      <Status {...status} />
                    </dd>
                  </div>
                )}
              </dl>
              <div className="tile-actions">
                <button className="button button-secondary button-sm" type="button">
                  Launch<span className="visually-hidden"> scenario {scenario.id}</span>
                </button>
                {run && (
                  <Link className="button button-secondary button-sm" href={routes.run(run.id)}>
                    View last run<span className="visually-hidden"> for scenario {scenario.id}</span>
                  </Link>
                )}
              </div>
            </li>
          );
        })}
      </ul>
    </>
  );
}
