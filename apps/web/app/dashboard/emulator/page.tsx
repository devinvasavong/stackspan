import { notFound } from "next/navigation";
import { EmulatorExplorer } from "@/components/emulator/emulator-explorer";
import { showEmulator } from "@/lib/nav";

export default function EmulatorPage() {
  if (!showEmulator) notFound();
  return <EmulatorExplorer />;
}
