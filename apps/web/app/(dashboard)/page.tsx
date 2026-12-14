import Link from "next/link";
import { IconPlay } from "@/components/icons";
import { RunTable } from "@/components/run/run-table";
import { Card } from "@/components/ui/card";
import { UsageList } from "@/components/ui/meter";
import { PageHeader } from "@/components/ui/page-header";
import { Sparkline } from "@/components/ui/sparkline";
import { Badge, Status } from "@/components/ui/status";
import { routes } from "@/lib/routes";
import { kpis, policyVersions, previews, runs, usage } from "@/lib/sample-data";
import { previewHealth } from "@/lib/status";

export default function OverviewPage() {
  const policy = policyVersions.find((p) => p.active)!;

  return (
    <>
      <PageHeader
        title="Overview"
        description="Last 24 hours"
        actions={
          <Link className="button button-primary" href={routes.demo}>
            <IconPlay size={14} /> Run a scenario
          </Link>
        }
      />

      <dl className="kpis" aria-label="Last 24 hours">
        {kpis.map((kpi) => (
          <div className="kpi" key={kpi.label}>
            <dt>{kpi.label}</dt>
            <dd>{kpi.value}</dd>
            <Sparkline values={kpi.series} />
          </div>
        ))}
      </dl>

      <Card title="Recent runs" id="recent-runs" href={routes.runs} hrefLabel="All runs" flush>
        <RunTable runs={runs} compact label="Recent runs" />
      </Card>

      <div className="overview-grid">
        <Card title={<>Release policy <Badge>v{policy.version}</Badge></>} id="policy-summary" href={routes.policy} hrefLabel="Edit policy" flush>
          <ul className="list">
            <li>
              <div className="list-main">
                <span className="list-title">Required checks</span>
                <span className="list-sub">{policy.requiredChecks.join(", ")}</span>
              </div>
              <span className="muted">{policy.requiredChecks.length}</span>
            </li>
            <li>
              <div className="list-main">
                <span className="list-title">Conditions</span>
                <span className="list-sub">{policy.conditions.map((c) => c.when).join(", ")}</span>
              </div>
              <span className="muted">{policy.conditions.length}</span>
            </li>
            <li>
              <div className="list-main">
                <span className="list-title">Approval</span>
                <span className="list-sub">Maintainer</span>
              </div>
            </li>
          </ul>
        </Card>

        <Card title="Previews" id="preview-summary" href={routes.previews} hrefLabel="All previews" flush>
          <ul className="list">
            {previews.map((preview) => (
              <li key={preview.id}>
                <div className="list-main">
                  <span className="list-title">{preview.url}</span>
                  <span className="list-sub">
                    <span className="mono">{preview.commitSha}</span> · {preview.createdAgo}
                  </span>
                </div>
                <Status {...previewHealth[preview.health]} />
              </li>
            ))}
          </ul>
        </Card>

        <Card title="Usage · Today" id="usage-summary" href={routes.usage} hrefLabel="Usage details" flush>
          <UsageList items={usage.quotas.slice(0, 3)} label="Usage today" />
        </Card>
      </div>
    </>
  );
}
