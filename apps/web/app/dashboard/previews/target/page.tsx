import type { Metadata } from "next";
import { PreviewTargetEditor } from "@/components/preview/preview-target-editor";

export const metadata: Metadata = { title: "Preview target" };

export default function PreviewTargetPage() {
  return <PreviewTargetEditor />;
}
