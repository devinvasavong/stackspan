import type { Metadata } from "next";
import { PolicyEditor } from "@/components/policy/policy-editor";
import { PolicyForm } from "@/components/policy/policy-form";
import { Card } from "@/components/ui/card";
import { PageHeader } from "@/components/ui/page-header";
import { Badge } from "@/components/ui/status";
import { conditionCatalog, policyVersions, repositories } from "@/lib/sample-data";

export const metadata: Metadata = { title: "Policy" };

// Live data: GET and POST /repositories/:id/policies (PRD §11) for the
// connected repository. Without a connection, the sample below is shown.
export default function PolicyPage() {
  return <PolicyEditor sample={<SamplePolicy />} />;
}

function SamplePolicy() {
  const active = policyVersions.find((p) => p.active)!;
  const repo = repositories[0];

  return (
    <>
      <PageHeader
        title="Release policy"
        meta={
          <>
            <span className="mono">{repo.fullName}</span>
            <Badge>v{active.version} active</Badge>
          </>
        }
      />

      <div className="policy-layout">
        <Card title="Edit policy" id="edit-policy">
          <PolicyForm policy={active} conditions={conditionCatalog} />
        </Card>

        <Card title="Versions" id="versions" flush>
          <ol className="list">
            {policyVersions.map((version) => (
              <li key={version.version}>
                <div className="list-main">
                  <span className="list-title">Version {version.version}</span>
                  <span className="list-sub">
                    {version.createdAt} · {version.createdBy}
                  </span>
                </div>
                {version.active && <Badge>Active</Badge>}
              </li>
            ))}
          </ol>
        </Card>
      </div>
    </>
  );
}
