import type { Metadata } from "next";
import Link from "next/link";
import { PageHeader } from "@/components/ui/page-header";
import { Status } from "@/components/ui/status";
import { routes } from "@/lib/routes";
import { getRun, previews } from "@/lib/sample-data";
import { previewHealth, provenance } from "@/lib/status";

export const metadata: Metadata = { title: "Previews" };

// Data source: preview records on each run (FR-12). Previews expire after 7 days.
export default function PreviewsPage() {
  return (
    <>
      <PageHeader
        title="Previews"
        actions={
          <Link className="button button-secondary" href={routes.previewTarget}>
            Preview target
          </Link>
        }
      />
      <section className="card" aria-labelledby="page-title">
        <div className="table-scroll" role="region" aria-label="Preview deployments" tabIndex={0}>
          <table className="table">
            <thead>
              <tr>
                <th scope="col">Preview</th>
                <th scope="col">Health</th>
                <th scope="col">Provenance</th>
                <th scope="col">Run</th>
                <th scope="col" className="num">Expires</th>
              </tr>
            </thead>
            <tbody>
              {previews.map((preview) => (
                <tr key={preview.id}>
                  <td>
                    <span className="row-link">{preview.url}</span>
                    <div className="cell-sub">
                      <span className="mono">{preview.commitSha}</span> · {preview.createdAgo}
                    </div>
                  </td>
                  <td>
                    <Status {...previewHealth[preview.health]} />
                  </td>
                  <td>
                    <Status {...provenance[preview.provenance]} />
                  </td>
                  <td>
                    {getRun(preview.runId) ? (
                      <Link className="text-link mono" href={routes.run(preview.runId)}>
                        {preview.runId}
                      </Link>
                    ) : (
                      <span className="mono muted">{preview.runId}</span>
                    )}
                  </td>
                  <td className="num muted">{preview.expiresIn}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>
    </>
  );
}
