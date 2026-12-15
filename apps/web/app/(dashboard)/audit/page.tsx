import type { Metadata } from "next";
import { LiveAudit } from "@/components/audit/live-audit";

export const metadata: Metadata = { title: "Audit log" };

export default function AuditPage() {
  return <LiveAudit />;
}
