import type { Metadata } from "next";
import { LiveRuns } from "@/components/run/live-runs";

export const metadata: Metadata = { title: "Runs" };

// Data source: GET /repositories/:id/runs, runs created from pull request events.
export default async function RunsPage({ searchParams }: { searchParams: Promise<{ status?: string }> }) {
  const { status = "all" } = await searchParams;
  return <LiveRuns filter={status} />;
}
