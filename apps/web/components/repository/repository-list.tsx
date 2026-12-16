"use client";

import { useState, type ReactNode } from "react";
import type { RepositoryChoices } from "@/lib/api";
import { apiUrl, routes } from "@/lib/routes";
import { matching, nameParts, useChooseRepository } from "@/lib/use-choose-repository";
import { IconSearch } from "../icons";
import { Notice } from "../ui/notice";
import { Status } from "../ui/status";

/** Choosing a repository to connect: a searchable list, one action per row. */
export function RepositoryList({
  choices,
  connectedId,
  action,
}: {
  choices: RepositoryChoices;
  connectedId: number | null;
  action?: ReactNode;
}) {
  const [query, setQuery] = useState("");
  const { choose, choosing, error } = useChooseRepository();
  const shown = matching(choices.repositories, query);

  return (
    <section className="card" aria-labelledby="choose-title">
      <header className="card-header repo-list-header">
        <div className="repo-list-title">
          <h2 id="choose-title">Choose a repository</h2>
          <p className="muted">Stackspan works on one at a time. You can switch from the top bar whenever you like.</p>
        </div>
        {action}
      </header>
      <label className="repo-search repo-list-search">
        <span className="visually-hidden">Search repositories</span>
        <IconSearch size={16} />
        <input type="search" placeholder="Search repositories…" value={query} onChange={(event) => setQuery(event.target.value)} autoComplete="off" />
      </label>
      {error ? (
        <div className="repo-list-error">
          <Notice compact tone="danger" role="alert" title="Couldn't connect the repository">
            {error}
          </Notice>
        </div>
      ) : null}
      <p className="visually-hidden" role="status">
        {query ? `${shown.length} of ${choices.repositories.length} repositories` : ""}
      </p>
      {shown.length === 0 ? (
        <p className="repo-list-empty muted">No repository matches “{query}”.</p>
      ) : (
        <ul className="repo-list">
          {shown.map(({ id, repository }) => {
            const { owner, name } = nameParts(repository);
            return (
              <li key={id}>
                <span className="team-avatar" aria-hidden="true">
                  {owner.slice(0, 1).toUpperCase()}
                </span>
                <span className="repo-list-name">
                  <span className="muted">{owner}/</span>
                  <strong>{name}</strong>
                </span>
                {id === connectedId ? (
                  <Status tone="success" label="Connected" />
                ) : (
                  <button
                    type="button"
                    className="button button-secondary button-sm"
                    onClick={() => choose(id, `${routes.connectRepository}?result=connected`)}
                    aria-disabled={choosing !== null || undefined}
                    aria-label={`Connect ${repository}`}
                  >
                    {choosing === id ? <span className="button-spinner" aria-hidden="true" /> : null}
                    Connect
                  </button>
                )}
              </li>
            );
          })}
        </ul>
      )}
      <footer className="card-footer">
        {choices.more ? `Only the first ${choices.repositories.length} are listed. Give the app fewer repositories to see the rest. ` : "Don't see it? "}
        <a className="text-link" href={apiUrl("github/install")}>
          Manage access on GitHub
        </a>
        , then{" "}
        <a className="text-link" href={apiUrl("github/connect")}>
          refresh the list
        </a>
        .
      </footer>
    </section>
  );
}
