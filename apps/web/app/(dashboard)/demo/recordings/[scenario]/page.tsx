import type { Metadata } from "next";
import { DemoRecording } from "@/components/demo/demo-run";

export const metadata: Metadata = { title: "Recorded demo run" };

// A saved real run from public/demo/recordings/<scenario>.json.
export default async function DemoRecordingPage({
  params,
  searchParams,
}: {
  params: Promise<{ scenario: string }>;
  searchParams: Promise<{ tab?: string }>;
}) {
  const { scenario } = await params;
  const { tab } = await searchParams;
  return <DemoRecording scenario={scenario} tab={tab === "changes" || tab === "activity" ? tab : "overview"} />;
}
