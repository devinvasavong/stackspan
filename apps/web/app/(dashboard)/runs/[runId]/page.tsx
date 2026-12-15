import type { Metadata } from "next";
import { LiveRunDetail } from "@/components/run/live-run";

export const metadata: Metadata = { title: "Run" };

// Data source: GET /repositories/:id/runs/:runId.
export default async function RunPage({
  params,
  searchParams,
}: {
  params: Promise<{ runId: string }>;
  searchParams: Promise<{ tab?: string }>;
}) {
  const { runId } = await params;
  const { tab } = await searchParams;
  return <LiveRunDetail runId={runId} tab={tab === "changes" || tab === "activity" ? tab : "overview"} />;
}
