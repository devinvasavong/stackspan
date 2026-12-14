import type { Metadata } from "next";
import { PolicyEditor } from "@/components/policy/policy-editor";

export const metadata: Metadata = { title: "Policy" };

// Live data: GET and POST /repositories/:id/policies (PRD §11).
export default function PolicyPage() {
  return <PolicyEditor />;
}
