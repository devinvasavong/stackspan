"use client";

import { useState, type FormEvent } from "react";
import type { PolicyVersion, ToolId } from "@/lib/types";

const gateable: ToolId[] = [
  "build",
  "unit_tests",
  "dependency_scan",
  "integration_tests",
  "migration_compatibility",
  "preview_health",
];

/**
 * Policy editor (PRD §6.3). Submitting will POST /repositories/:id/policies and
 * create a new immutable version; until the API exists it only validates.
 */
export function PolicyForm({ policy, conditions }: { policy: PolicyVersion; conditions: string[] }) {
  const [message, setMessage] = useState("");
  const [error, setError] = useState<string | null>(null);

  function onSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    const required = data.getAll("required");
    if (!required.includes("build")) {
      setError("build must stay required.");
      setMessage("");
      event.currentTarget.querySelector<HTMLInputElement>('input[value="build"]')?.focus();
      return;
    }
    setError(null);
    setMessage("Valid. Not saved: sample workspace.");
  }

  return (
    <form className="form" onSubmit={onSubmit} noValidate aria-describedby="policy-form-status">
      <fieldset className="fieldset" aria-describedby={error ? "required-error" : undefined}>
        <legend>Required checks</legend>
        <div className="checks">
          {gateable.map((tool) => (
            <label className="check" key={tool}>
              <input
                type="checkbox"
                name="required"
                value={tool}
                defaultChecked={policy.requiredChecks.includes(tool)}
                aria-invalid={tool === "build" && error ? true : undefined}
              />
              <span className="mono">{tool}</span>
            </label>
          ))}
        </div>
        {/* Always rendered so the message never pushes the form down. */}
        <p className="field-error" id="required-error">
          {error}
        </p>
      </fieldset>

      <fieldset className="fieldset">
        <legend>Conditions</legend>
        <div className="table-scroll" role="region" aria-label="Conditions" tabIndex={0}>
          <table className="table table-bordered">
            <thead>
              <tr>
                <th scope="col">When</th>
                <th scope="col">Also require</th>
              </tr>
            </thead>
            <tbody>
              {conditions.map((when) => {
                const rule = policy.conditions.find((c) => c.when === when);
                return (
                  <tr key={when}>
                    <td className="mono">{when}</td>
                    <td className="mono">{rule ? rule.require.join(", ") : <span className="muted">—</span>}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      </fieldset>

      <fieldset className="fieldset">
        <legend>Approval and limits</legend>
        <div className="field-grid">
          <div className="field">
            <label className="field-label" htmlFor="approval-role">
              Approver role
            </label>
            <select className="select" id="approval-role" name="approvalRole" defaultValue={policy.approvalRole}>
              <option value="maintainer">Maintainer</option>
            </select>
          </div>
          <NumberField id="max-minutes" label="Max execution minutes" value={policy.limits.maxExecutionMinutes} />
          <NumberField id="max-revisions" label="Max plan revisions" value={policy.limits.maxPlanRevisions} />
          <NumberField id="max-retries" label="Transient retries per node" value={policy.limits.maxTransientRetriesPerNode} />
          <NumberField id="max-model-calls" label="Max model calls" value={policy.limits.maxModelCalls} />
        </div>
      </fieldset>

      <div className="form-actions">
        <button className="button button-primary" type="submit">
          Save as version {policy.version + 1}
        </button>
        <p className="form-status" id="policy-form-status" role="status">
          {message}
        </p>
      </div>
    </form>
  );
}

function NumberField({ id, label, value }: { id: string; label: string; value: number }) {
  return (
    <div className="field">
      <label className="field-label" htmlFor={id}>
        {label}
      </label>
      <input className="input" id={id} name={id} type="number" inputMode="numeric" min={0} defaultValue={value} />
    </div>
  );
}
