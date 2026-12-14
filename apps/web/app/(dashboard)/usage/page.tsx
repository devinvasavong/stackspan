import type { Metadata } from "next";
import { Card } from "@/components/ui/card";
import { UsageList } from "@/components/ui/meter";
import { PageHeader } from "@/components/ui/page-header";
import { usage } from "@/lib/sample-data";

export const metadata: Metadata = { title: "Usage" };

// Workspace limits and metered cost (FR-17, PRD §16).
export default function UsagePage() {
  return (
    <>
      <PageHeader title="Usage" description="New runs are refused once a workspace limit is reached." />
      <div className="two-col">
        <Card title={`Limits · ${usage.period}`} id="limits" flush footer={<span>Resets daily at 00:00 UTC</span>}>
          <UsageList items={usage.quotas} label={`Limits ${usage.period.toLowerCase()}`} />
        </Card>
        <Card title="Estimated cost · Today" id="cost" flush footer={<span>Sample figures. Measure actual billed usage before launch.</span>}>
          <table className="table">
            <caption className="visually-hidden">Estimated cost by service</caption>
            <thead>
              <tr>
                <th scope="col">Service</th>
                <th scope="col" className="num">Cost</th>
              </tr>
            </thead>
            <tbody>
              {usage.cost.map((row) => (
                <tr key={row.item}>
                  <td>{row.item}</td>
                  <td className="num">{row.amount}</td>
                </tr>
              ))}
            </tbody>
            <tfoot>
              <tr>
                <th scope="row">Total</th>
                <td className="num total">{usage.total}</td>
              </tr>
            </tfoot>
          </table>
        </Card>
      </div>
    </>
  );
}
