"use client";

import { useState } from "react";
import { api, type RepositoryChoices } from "./api";

export type Choice = RepositoryChoices["repositories"][number];

/** Connects one of the sign-in's repositories, then loads `next` (the current page by default). */
export function useChooseRepository() {
  const [choosing, setChoosing] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function choose(id: number, next?: string) {
    if (choosing !== null) return;
    setChoosing(id);
    setError(null);
    const response = await api.chooseRepository(id);
    if (!response.ok) {
      setChoosing(null);
      setError(response.data.message);
      return;
    }
    // A full load, so nothing on screen still belongs to the previous repository.
    if (next) window.location.assign(next);
    else window.location.reload();
  }

  return { choose, choosing, error };
}

/** Repositories whose `owner/name` contains every word typed. */
export function matching(repositories: Choice[], query: string) {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  return repositories.filter(({ repository }) => words.every((word) => repository.toLowerCase().includes(word)));
}

/** `owner/name`, split. */
export function nameParts(repository: string) {
  const slash = repository.indexOf("/");
  return { owner: repository.slice(0, slash), name: repository.slice(slash + 1) };
}
