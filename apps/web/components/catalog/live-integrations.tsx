"use client";

import Link from "next/link";
import { useCallback, useEffect, useState } from "react";
import { api, type Integrations } from "@/lib/api";
import { showEmulator } from "@/lib/nav";
import { routes } from "@/lib/routes";
import type { Tone } from "@/lib/status";
import { LoadError, TableSkeleton } from "../ui/live-states";
import { Status } from "../ui/status";

type Tile = {
  name: string;
  purpose: string;
  status: { label: string; tone: Tone };
  detail: React.ReactNode;
  action?: { href: string; label: string };
};

const on = (label = "Connected") => ({ label, tone: "success" as Tone });
const off = (label = "Not set up") => ({ label, tone: "neutral" as Tone });

/** What the API server is configured with, read from `GET /integrations`. */
function tiles(i: Integrations): Tile[] {
  return [
    {
      name: "GitHub App",
      purpose: "Reads pull requests, dispatches the catalog's workflows and reads their results.",
      status: i.github.configured ? (i.github.webhooks ? on() : { label: "No webhooks", tone: "progress" }) : off(),
      detail: i.github.configured ? (
        <>
          App <span className="mono">{i.github.app_slug}</span>
          {i.github.webhooks ? " · pull request webhooks verified" : " · set a webhook secret to start runs from pull requests"}
        </>
      ) : (
        "Set the GitHub App's id, slug and private key on the API server."
      ),
      action: i.github.configured ? { href: routes.repositories, label: "Repositories" } : undefined,
    },
    {
      name: "Amazon Bedrock",
      purpose: "Plans the checks for each change within the release policy.",
      status: i.model ? on() : off("Policy only"),
      detail: i.model ? <span className="mono">{i.model}</span> : "Without a model, plans come from the release policy alone.",
    },
    {
      name: "AWS Amplify",
      purpose: "Hosts each verified build as an isolated preview.",
      status: { label: "Per repository", tone: "neutral" },
      detail: "Each repository names its own Amplify app and the role Stackspan assumes to deploy.",
      action: { href: routes.previewTarget, label: "Preview target" },
    },
    {
      name: "Storage",
      purpose: "Keeps runs, policies, sessions and the audit history.",
      status: i.store === "dynamodb" ? on("DynamoDB") : { label: "In memory", tone: "progress" },
      detail: i.store === "dynamodb" ? (showEmulator ? "Amazon DynamoDB, or its local emulator." : "Amazon DynamoDB.") : "Everything is lost when the API restarts.",
      action: showEmulator && i.store === "dynamodb" ? { href: routes.emulator, label: "Browse tables" } : undefined,
    },
    {
      name: "Work queue",
      purpose: "Carries runs from planning to dispatch to results.",
      status: i.queue === "sqs" ? on("Amazon SQS") : on("In process"),
      detail: i.queue === "sqs" ? "Each step is a message, retried on failure." : "Steps run inside the API process.",
    },
    {
      name: "Public demo",
      purpose: "Lets visitors launch the scenarios on a sandbox repository.",
      status: i.demo ? on("Live") : off("Recordings only"),
      detail: i.demo ? <span className="mono">{i.demo}</span> : "Visitors can replay recorded runs; live launches are off.",
      action: { href: routes.demo, label: "Open demo" },
    },
  ];
}

export function LiveIntegrations() {
  const [state, setState] = useState<{ kind: "loading" } | { kind: "error"; message: string } | { kind: "ready"; data: Integrations }>({
    kind: "loading",
  });
  const load = useCallback(async () => {
    setState({ kind: "loading" });
    const result = await api.integrations();
    setState(result.ok ? { kind: "ready", data: result.data } : { kind: "error", message: result.data.message });
  }, []);
  useEffect(() => {
    void load();
  }, [load]);

  if (state.kind === "loading") return <TableSkeleton label="Loading integrations" rows={3} />;
  if (state.kind === "error") return <LoadError title="Couldn't load integrations" message={state.message} onRetry={load} />;

  return (
    <ul className="tile-grid">
      {tiles(state.data).map((tile) => (
        <li className="tile" key={tile.name}>
          <div className="tile-head">
            <h2>{tile.name}</h2>
            <Status {...tile.status} />
          </div>
          <p className="muted">{tile.purpose}</p>
          <p className="tile-foot">{tile.detail}</p>
          {tile.action ? (
            <Link className="button button-secondary button-sm" href={tile.action.href}>
              {tile.action.label}
            </Link>
          ) : null}
        </li>
      ))}
    </ul>
  );
}
