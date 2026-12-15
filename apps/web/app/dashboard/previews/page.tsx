import type { Metadata } from "next";
import { LivePreviews } from "@/components/preview/live-previews";

export const metadata: Metadata = { title: "Previews" };

// Data source: GET /repositories/:id/preview-target. Deployment records come with dispatch (FR-07, FR-12).
export default function PreviewsPage() {
  return <LivePreviews />;
}
