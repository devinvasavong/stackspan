import type { Metadata } from "next";
import { DemoScenarios } from "@/components/demo/demo-scenarios";

export const metadata: Metadata = { title: "Demo scenarios" };

// Public demo (FR-16): GET /demo, POST /demo/runs. No session needed.
export default function DemoPage() {
  return <DemoScenarios />;
}
