import type { Metadata } from "next";
import Link from "next/link";
import { IconPlus, IconRepo } from "@/components/icons";
import { PageHeader } from "@/components/ui/page-header";
import { Badge, Status } from "@/components/ui/status";
import { routes } from "@/lib/routes";
import { repositories } from "@/lib/sample-data";

export const metadata: Metadata = { title: "Repositories" };

// Data source: GET /repositories (PRD §11, FR-01).
export default function RepositoriesPage() {
  return (
    <>
      <PageHeader
        title="Repositories"
        actions={
          <Link className="button button-primary" href={routes.connectRepository}>
            <IconPlus size={16} /> Connect repository
          </Link>
        }
      />

      <div className="stack">
        {repositories.map((repo) => {
          const missing = repo.templates.filter((t) => !t.present);
          return (
            <section className="card" key={repo.id} aria-labelledby={`${repo.id}-title`}>
              <header className="card-header">
                <h2 className="card-title" id={`${repo.id}-title`}>
                  <IconRepo size={16} /> <span className="mono">{repo.fullName}</span>
                </h2>
                <Badge>Policy v{repo.policyVersion}</Badge>
              </header>
              <dl className="details">
                <div>
                  <dt>GitHub App</dt>
                  <dd>
                    <Status tone={repo.installation === "installed" ? "success" : "danger"} label={repo.installation === "installed" ? "Installed" : "Missing"} />
                  </dd>
                </div>
                <div>
                  <dt>Workflow templates</dt>
                  <dd>
                    <Status
                      tone={missing.length ? "progress" : "success"}
                      label={missing.length ? `${missing.length} missing` : `${repo.templates.length} of ${repo.templates.length} present`}
                    />
                  </dd>
                </div>
                <div>
                  <dt>Trusted workflow</dt>
                  <dd className="mono">{repo.trustedWorkflowRef}</dd>
                </div>
                <div>
                  <dt>Preview target</dt>
                  <dd className="mono">{repo.previewTarget}</dd>
                </div>
              </dl>
              {missing.length > 0 && (
                <footer className="card-footer">
                  Add <span className="mono">{missing.map((t) => t.name).join(", ")}</span> to enable preview deployments.
                </footer>
              )}
            </section>
          );
        })}
      </div>
    </>
  );
}
