import type { Metadata } from "next";
import { PageHeader } from "@/components/ui/page-header";
import { tools } from "@/lib/sample-data";

export const metadata: Metadata = { title: "Tool catalog" };

// Static catalog (PRD §10). The executor dispatches only these tools.
export default function ToolsPage() {
  return (
    <>
      <PageHeader title="Tool catalog" description="The only actions the planner can request. Workflows are pinned to a trusted revision." />
      <section className="card" aria-labelledby="page-title">
        <div className="table-scroll" role="region" aria-label="Tools" tabIndex={0}>
          <table className="table">
            <thead>
              <tr>
                <th scope="col">Tool</th>
                <th scope="col">Input</th>
                <th scope="col">Evidence</th>
                <th scope="col">Workflow</th>
              </tr>
            </thead>
            <tbody>
              {tools.map((tool) => (
                <tr key={tool.id}>
                  <td className="mono nowrap">{tool.id}</td>
                  <td className="muted">{tool.input}</td>
                  <td className="muted">{tool.evidence}</td>
                  <td className="mono nowrap">
                    {tool.workflow}
                    {tool.pinnedRef !== "—" && <span className="muted">@{tool.pinnedRef}</span>}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>
    </>
  );
}
