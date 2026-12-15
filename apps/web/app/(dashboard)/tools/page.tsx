import type { Metadata } from "next";
import { LiveTools } from "@/components/catalog/live-tools";
import { PageHeader } from "@/components/ui/page-header";

export const metadata: Metadata = { title: "Tool catalog" };

// The planner can request only these tools, and each runs a fixed workflow from
// the repository's default branch, never from the pull request (PRD §10).
export default function ToolsPage() {
  return (
    <>
      <PageHeader
        title="Tool catalog"
        description="The only actions a plan can contain. Workflows run from the default branch, so a pull request can't change what a check does."
      />
      <LiveTools />
    </>
  );
}
