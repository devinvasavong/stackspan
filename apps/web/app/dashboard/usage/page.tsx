import type { Metadata } from "next";
import { LiveUsage } from "@/components/usage/live-usage";

export const metadata: Metadata = { title: "Usage" };

// The server's operational limits and today's use (FR-17).
export default function UsagePage() {
  return <LiveUsage />;
}
