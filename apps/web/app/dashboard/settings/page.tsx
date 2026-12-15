import type { Metadata } from "next";
import { ConnectionCard } from "@/components/settings/connection-card";
import { ThemeSelect } from "@/components/theme/theme-controls";
import { Card } from "@/components/ui/card";
import { PageHeader } from "@/components/ui/page-header";

export const metadata: Metadata = { title: "Settings" };

export default function SettingsPage() {
  return (
    <>
      <PageHeader title="Settings" />

      <ConnectionCard />

      <Card title="Appearance" id="appearance">
        <div className="setting-row">
          <div className="setting-copy">
            <label className="field-label" htmlFor="interface-theme">
              Interface theme
            </label>
            <p className="field-hint">Saved in this browser.</p>
          </div>
          <div className="setting-control">
            <ThemeSelect id="interface-theme" />
          </div>
        </div>
      </Card>
    </>
  );
}
