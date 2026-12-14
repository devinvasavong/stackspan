import type { Metadata } from "next";
import { ConnectSteps } from "@/components/onboarding/connect-steps";
import { PageHeader } from "@/components/ui/page-header";

export const metadata: Metadata = { title: "Connect repository" };

// Onboarding flow (PRD §6.1). GitHub's install callback (GET /github/setup on
// the Rust API) redirects here with ?result= saying how the install went.
export default async function ConnectRepositoryPage({ searchParams }: { searchParams: Promise<{ result?: string | string[] }> }) {
  const { result } = await searchParams;
  return (
    <>
      <PageHeader title="Connect a repository" description="Supported: GitHub-hosted Node.js and Next.js repositories." />
      <ConnectSteps result={typeof result === "string" ? result : undefined} />
    </>
  );
}
