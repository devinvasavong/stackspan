import type { CheckStatus, NodeStatus, RunStatus } from "./types";

/** Visual tone. Each tone has one color, and color is always paired with an icon and a label. */
export type Tone = "success" | "progress" | "danger" | "neutral" | "pending";

type Presentation = { label: string; tone: Tone };

export const runStatus: Record<RunStatus, Presentation> = {
  queued: { label: "Queued", tone: "pending" },
  analyzing: { label: "Analyzing", tone: "progress" },
  planning: { label: "Planning", tone: "progress" },
  validating: { label: "Validating", tone: "progress" },
  executing: { label: "Executing", tone: "progress" },
  replanning: { label: "Replanning", tone: "progress" },
  evaluating: { label: "Evaluating", tone: "progress" },
  awaiting_approval: { label: "Awaiting approval", tone: "pending" },
  release_ready: { label: "Release-ready", tone: "success" },
  rejected: { label: "Rejected", tone: "danger" },
  blocked: { label: "Blocked", tone: "danger" },
  failed: { label: "Failed", tone: "danger" },
  timed_out: { label: "Timed out", tone: "danger" },
  superseded: { label: "Superseded", tone: "neutral" },
  cancelled: { label: "Cancelled", tone: "neutral" },
};

export const nodeStatus: Record<NodeStatus, Presentation> = {
  pending: { label: "Pending", tone: "pending" },
  queued: { label: "Queued", tone: "pending" },
  running: { label: "Running", tone: "progress" },
  passed: { label: "Passed", tone: "success" },
  failed: { label: "Failed", tone: "danger" },
  skipped: { label: "Skipped", tone: "neutral" },
};

export const checkStatus: Record<CheckStatus, Presentation> = {
  satisfied: { label: "Satisfied", tone: "success" },
  unmet: { label: "Unmet", tone: "danger" },
  unavailable: { label: "Unavailable", tone: "neutral" },
  pending: { label: "Pending", tone: "pending" },
};

export const isActive = (status: RunStatus) => runStatus[status].tone === "progress";

export const previewHealth: Record<"healthy" | "unhealthy" | "pending", Presentation> = {
  healthy: { label: "Healthy", tone: "success" },
  unhealthy: { label: "Unhealthy", tone: "danger" },
  pending: { label: "Pending", tone: "pending" },
};

export const provenance: Record<"verified" | "mismatch" | "pending", Presentation> = {
  verified: { label: "Verified", tone: "success" },
  mismatch: { label: "Commit mismatch", tone: "danger" },
  pending: { label: "Pending", tone: "pending" },
};

export const integrationStatus: Record<"connected" | "not_connected" | "needs_attention", Presentation> = {
  connected: { label: "Connected", tone: "success" },
  not_connected: { label: "Not connected", tone: "neutral" },
  needs_attention: { label: "Needs attention", tone: "progress" },
};
