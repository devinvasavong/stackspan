import type { ReactNode } from "react";
import type { PolicyIssue } from "@/lib/api";

/**
 * Renders a field and the issues the API reported for it. The child gets the
 * id of the messages (for aria-describedby) and whether any is an error.
 */
export function FieldIssues({
  field,
  issues,
  children,
}: {
  field: string;
  issues: PolicyIssue[];
  children: (describedBy: string | undefined, invalid: boolean) => ReactNode;
}) {
  const id = `issues-${field.replace(/[^a-z0-9_-]/gi, "-")}`;
  const invalid = issues.some((i) => i.severity === "error");
  return (
    <div className="field-with-issues">
      {children(issues.length > 0 ? id : undefined, invalid)}
      {issues.length > 0 && (
        <div id={id}>
          {issues.map((issue) => (
            <p key={issue.message} className={issue.severity === "error" ? "field-error" : "field-warning"}>
              {issue.severity === "warning" && <span className="visually-hidden">Warning: </span>}
              {issue.message}
            </p>
          ))}
        </div>
      )}
    </div>
  );
}

/** The id `FieldIssues` gives a field's messages, for links to them. */
export const issuesId = (field: string) => `issues-${field.replace(/[^a-z0-9_-]/gi, "-")}`;
