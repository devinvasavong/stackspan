import type { Metadata } from "next";
import { DemoRun } from "@/components/demo/demo-run";

export const metadata: Metadata = { title: "Demo run" };

// A live demo run, sanitized: GET /demo/runs/:id.
export default async function DemoRunPage({
  params,
  searchParams,
}: {
  params: Promise<{ runId: string }>;
  searchParams: Promise<{ tab?: string }>;
}) {
  const { runId } = await params;
  const { tab } = await searchParams;
  return <DemoRun runId={runId} tab={tab === "changes" || tab === "activity" ? tab : "overview"} />;
}
