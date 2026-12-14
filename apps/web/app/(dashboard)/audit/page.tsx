import type { Metadata } from "next";
import Link from "next/link";
import { PageHeader } from "@/components/ui/page-header";
import { Status } from "@/components/ui/status";
import { routes } from "@/lib/routes";
import { auditEvents } from "@/lib/sample-data";
import type { Tone } from "@/lib/status";
import type { AuditEvent } from "@/lib/types";

export const metadata: Metadata = { title: "Audit log" };

const outcome: Record<AuditEvent["outcome"], { label: string; tone: Tone }> = {
  permitted: { label: "Permitted", tone: "success" },
  denied: { label: "Denied", tone: "danger" },
  recorded: { label: "Recorded", tone: "neutral" },
};

const actorLabel: Record<AuditEvent["actorType"], string> = {
  system: "System",
  agent: "Agent",
  user: "User",
  provider: "Provider",
};

// Data source: GET /runs/:id/events, aggregated per workspace (PRD §11, FR-15).
export default function AuditPage() {
  return (
    <>
      <PageHeader title="Audit log" />
      <section className="card" aria-labelledby="page-title">
        <div className="table-scroll" role="region" aria-label="Audit events" tabIndex={0}>
          <table className="table">
            <thead>
              <tr>
                <th scope="col">Time</th>
                <th scope="col">Actor</th>
                <th scope="col">Action</th>
                <th scope="col">Outcome</th>
                <th scope="col">Run</th>
                <th scope="col">Evidence</th>
              </tr>
            </thead>
            <tbody>
              {auditEvents.map((event) => (
                <tr key={event.id}>
                  <td className="mono muted nowrap">{event.at}</td>
                  <td className="nowrap">
                    {event.actor}
                    <div className="cell-sub">{actorLabel[event.actorType]}</div>
                  </td>
                  <td>{event.action}</td>
                  <td>
                    <Status {...outcome[event.outcome]} />
                  </td>
                  <td>
                    <Link className="text-link mono" href={routes.run(event.runId)}>
                      {event.runId}
                    </Link>
                  </td>
                  <td className="mono muted">{event.evidenceRef ?? "—"}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>
    </>
  );
}
