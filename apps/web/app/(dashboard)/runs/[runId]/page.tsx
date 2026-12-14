import type { Metadata } from "next";
import { LiveRunDetail } from "@/components/run/live-run";

export const metadata: Metadata = { title: "Run" };

// Data source: GET /repositories/:id/runs/:runId.
export default async function RunPage({ params }: { params: Promise<{ runId: string }> }) {
  const { runId } = await params;
  return <LiveRunDetail runId={runId} />;
}
