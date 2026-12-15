"use client";

import { useCallback, useEffect, useState } from "react";
import { api, type CatalogTool } from "@/lib/api";
import { toolLabels } from "@/lib/run-format";
import { LoadError, TableSkeleton } from "../ui/live-states";

const label = (id: string) => toolLabels[id] ?? id;

/** The fixed execution catalog (PRD §10), as the API serves it. */
export function LiveTools() {
  const [state, setState] = useState<{ kind: "loading" } | { kind: "error"; message: string } | { kind: "ready"; tools: CatalogTool[] }>({
    kind: "loading",
  });
  const load = useCallback(async () => {
    setState({ kind: "loading" });
    const result = await api.tools();
    setState(result.ok ? { kind: "ready", tools: result.data.tools } : { kind: "error", message: result.data.message });
  }, []);
  useEffect(() => {
    void load();
  }, [load]);

  if (state.kind === "loading") return <TableSkeleton label="Loading the catalog" rows={8} />;
  if (state.kind === "error") return <LoadError title="Couldn't load the catalog" message={state.message} onRetry={load} />;

  return (
    <section className="card" aria-label="Tools">
      <div className="table-scroll" role="region" aria-label="Tools" tabIndex={0}>
        <table className="table">
          <thead>
            <tr>
              <th scope="col">Tool</th>
              <th scope="col">What it does</th>
              <th scope="col">Needs</th>
              <th scope="col">Workflow</th>
              <th scope="col" className="num">
                Typical
              </th>
            </tr>
          </thead>
          <tbody>
            {state.tools.map((tool) => (
              <tr key={tool.name}>
                <td className="nowrap">
                  {label(tool.name)}
                  <div className="cell-sub mono">{tool.name}</div>
                </td>
                <td className="muted cell-prose">{tool.description}</td>
                <td className="muted">{tool.needs.length ? tool.needs.map(label).join(", ") : "—"}</td>
                <td className="nowrap">
                  {tool.workflow ? <span className="mono">{tool.workflow}</span> : <span className="muted">Stackspan</span>}
                </td>
                <td className="num muted nowrap">{tool.minutes} min</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}
