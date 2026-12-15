import type { Metadata } from "next";
import { LiveIntegrations } from "@/components/catalog/live-integrations";
import { PageHeader } from "@/components/ui/page-header";

export const metadata: Metadata = { title: "Integrations" };

export default function IntegrationsPage() {
  return (
    <>
      <PageHeader title="Integrations" description="The services this Stackspan server is set up with. They're configured on the server, not here." />
      <LiveIntegrations />
    </>
  );
}
