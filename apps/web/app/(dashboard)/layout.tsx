import { AppShell } from "@/components/shell/app-shell";
import { Toaster } from "@/components/ui/toast";

export default function DashboardLayout({ children }: Readonly<{ children: React.ReactNode }>) {
  return (
    <>
      <AppShell>{children}</AppShell>
      <Toaster />
    </>
  );
}
