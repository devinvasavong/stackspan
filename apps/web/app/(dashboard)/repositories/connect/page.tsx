import type { Metadata } from "next";
import { PageHeader } from "@/components/ui/page-header";
import { StatusIcon } from "@/components/ui/status";

export const metadata: Metadata = { title: "Connect repository" };

const steps = [
  { title: "Install the GitHub App", body: "Select exactly one repository. Intent requests read, workflow dispatch and checks permissions.", action: "Install on GitHub" },
  { title: "Verify workflow templates", body: "intent-ci.yml, intent-preview.yml and intent.policy.yml must exist on the default branch.", action: "Check repository" },
  { title: "Set the release policy", body: "Choose required checks, conditions, approval and limits.", action: "Open policy editor" },
  { title: "Configure the preview target", body: "Pick an isolated AWS Amplify app. No production credentials.", action: "Choose target" },
  { title: "Enable pull request events", body: "New pull requests and pushes start runs against the exact commit.", action: "Enable events" },
];

// Onboarding flow (PRD §6.1). Each step will call POST /repositories and related routes.
export default function ConnectRepositoryPage() {
  return (
    <>
      <PageHeader title="Connect a repository" description="Supported: GitHub-hosted Node.js and Next.js repositories." />
      <ol className="steps">
        {steps.map((step, index) => (
          <li className="step" key={step.title} aria-current={index === 0 ? "step" : undefined}>
            <span className="step-marker" aria-hidden="true">
              {index + 1}
            </span>
            <div className="step-copy">
              <h2>{step.title}</h2>
              <p>{step.body}</p>
            </div>
            {index === 0 ? (
              <button className="button button-primary" type="button">
                {step.action}
              </button>
            ) : (
              <span className="step-locked">
                <StatusIcon tone="pending" /> Waiting
              </span>
            )}
          </li>
        ))}
      </ol>
    </>
  );
}
