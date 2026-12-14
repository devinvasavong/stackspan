import type { Metadata } from "next";
import { ThemeSelect } from "@/components/theme/theme-controls";
import { Card } from "@/components/ui/card";
import { PageHeader } from "@/components/ui/page-header";
import { Badge } from "@/components/ui/status";
import { workspace } from "@/lib/sample-data";

export const metadata: Metadata = { title: "Settings" };

const members = [
  { name: "Demo maintainer", email: "maintainer@example.com", role: "Maintainer" },
  { name: "Mara", email: "mara@example.com", role: "Developer" },
  { name: "Jun", email: "jun@example.com", role: "Developer" },
];

export default function SettingsPage() {
  return (
    <>
      <PageHeader title="Settings" />

      <Card title="General" id="general">
        <div className="form">
          <div className="field field-narrow">
            <label className="field-label" htmlFor="workspace-name">
              Workspace name
            </label>
            <input className="input" id="workspace-name" name="workspaceName" defaultValue={workspace.name} autoComplete="organization" />
          </div>
          <div className="field field-narrow">
            <label className="field-label" htmlFor="retention">
              Evidence retention
            </label>
            <select className="select" id="retention" name="retention" defaultValue="7">
              <option value="7">7 days</option>
              <option value="30">30 days</option>
            </select>
          </div>
          <div className="form-actions">
            <button className="button button-primary" type="button">
              Save
            </button>
          </div>
        </div>
      </Card>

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

      <Card title="Members" id="members" flush>
        <ul className="list">
          {members.map((member) => (
            <li key={member.email}>
              <span className="avatar" aria-hidden="true">
                {member.name[0]}
              </span>
              <div className="list-main">
                <span className="list-title">{member.name}</span>
                <span className="list-sub">{member.email}</span>
              </div>
              <Badge>{member.role}</Badge>
            </li>
          ))}
        </ul>
      </Card>

    </>
  );
}
