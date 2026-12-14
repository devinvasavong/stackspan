import type { Metadata } from "next";
import { PageHeader } from "@/components/ui/page-header";
import { Status } from "@/components/ui/status";
import { integrations } from "@/lib/sample-data";
import { integrationStatus } from "@/lib/status";

export const metadata: Metadata = { title: "Integrations" };

export default function IntegrationsPage() {
  return (
    <>
      <PageHeader title="Integrations" />
      <ul className="tile-grid">
        {integrations.map((integration) => (
          <li className="tile" key={integration.id}>
            <div className="tile-head">
              <h2>{integration.name}</h2>
              <Status {...integrationStatus[integration.status]} />
            </div>
            <p className="muted">{integration.purpose}</p>
            <p className="tile-foot">{integration.detail}</p>
            <button className="button button-secondary button-sm" type="button">
              {integration.status === "connected" ? "Manage" : "Connect"}
              <span className="visually-hidden"> {integration.name}</span>
            </button>
          </li>
        ))}
      </ul>
    </>
  );
}
