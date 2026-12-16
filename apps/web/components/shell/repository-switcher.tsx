"use client";

import { usePathname } from "next/navigation";
import { useEffect, useRef, useState } from "react";
import { api } from "@/lib/api";
import { apiUrl, routes } from "@/lib/routes";
import { matching, nameParts, useChooseRepository, type Choice } from "@/lib/use-choose-repository";
import { IconCheck, IconPlus, IconRefresh, IconSearch, IconSelector } from "../icons";

/**
 * Switches the connected repository from the top bar. The search field keeps
 * focus and the arrow keys move through the list (the ARIA combobox pattern).
 */
export function RepositorySwitcher({ connectedId }: { connectedId: number | null }) {
  const pathname = usePathname();
  const root = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const [repositories, setRepositories] = useState<Choice[] | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const { choose, choosing, error } = useChooseRepository();

  useEffect(() => setOpen(false), [pathname]);

  useEffect(() => {
    if (!open) return;
    let stopped = false;
    setQuery("");
    setActive(0);
    setFailed(null);
    api.repositories().then((result) => {
      if (stopped) return;
      setRepositories(result.ok ? result.data.repositories : []);
      // A 401 or an empty list means signing in again; anything else is a fault.
      if (!result.ok && result.status !== 404) setFailed(result.data.message);
    });
    const outside = (event: PointerEvent) => {
      if (!root.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener("pointerdown", outside);
    return () => {
      stopped = true;
      document.removeEventListener("pointerdown", outside);
    };
  }, [open]);

  // Grouped by owner, in the order the keyboard moves through them.
  const groups = new Map<string, Choice[]>();
  for (const choice of matching(repositories ?? [], query)) {
    const { owner } = nameParts(choice.repository);
    groups.set(owner, [...(groups.get(owner) ?? []), choice]);
  }
  const shown = [...groups.values()].flat();
  const current = shown[Math.min(active, shown.length - 1)];

  useEffect(() => {
    list.current?.querySelector("[data-active]")?.scrollIntoView({ block: "nearest" });
  }, [active]);

  function pick(choice: Choice) {
    if (choice.id === connectedId) {
      setOpen(false);
      button.current?.focus();
      return;
    }
    // A run belongs to the repository being left, so go to the new one's list.
    const next = pathname.startsWith(`${routes.runs}/`) ? routes.runs : undefined;
    choose(choice.id, pathname === routes.connectRepository ? `${pathname}?result=connected` : next);
  }

  function onKeyDown(event: React.KeyboardEvent) {
    if (event.nativeEvent.isComposing) return;
    const last = shown.length - 1;
    if (event.key === "ArrowDown") setActive((i) => (i >= last ? 0 : i + 1));
    else if (event.key === "ArrowUp") setActive((i) => (i <= 0 ? Math.max(last, 0) : i - 1));
    else if (event.key === "Enter" && current) pick(current);
    else return;
    event.preventDefault();
  }

  return (
    <div
      className="switcher"
      ref={root}
      onKeyDown={(event) => {
        if (event.key !== "Escape" || !open) return;
        event.stopPropagation();
        setOpen(false);
        button.current?.focus();
      }}
      onBlur={(event) => {
        if (event.relatedTarget && !root.current?.contains(event.relatedTarget)) setOpen(false);
      }}
    >
      <button
        ref={button}
        type="button"
        className="switcher-button"
        aria-label="Switch repository"
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => setOpen((value) => !value)}
      >
        <IconSelector size={16} />
      </button>
      {open ? (
        <div className="switcher-popover" role="dialog" aria-label="Switch repository">
          <label className="repo-search">
            <span className="visually-hidden">Find a repository</span>
            <IconSearch size={16} />
            <input
              autoFocus
              type="text"
              role="combobox"
              aria-expanded="true"
              aria-controls="switcher-list"
              aria-activedescendant={current ? `switch-${current.id}` : undefined}
              aria-autocomplete="list"
              autoComplete="off"
              placeholder="Find repository…"
              value={query}
              onChange={(event) => {
                setQuery(event.target.value);
                setActive(0);
              }}
              onKeyDown={onKeyDown}
            />
          </label>
          <div className="switcher-list" id="switcher-list" role="listbox" aria-label="Repositories" aria-busy={repositories === null} ref={list}>
            {[...groups].map(([owner, choices]) => (
              <div role="group" aria-label={owner} key={owner}>
                <div className="switcher-owner" aria-hidden="true">
                  {owner}
                </div>
                {choices.map((choice) => (
                  <div
                    key={choice.id}
                    id={`switch-${choice.id}`}
                    role="option"
                    aria-selected={choice.id === connectedId}
                    aria-disabled={choosing !== null || undefined}
                    className="switcher-option"
                    data-active={choice === current || undefined}
                    onPointerMove={() => setActive(shown.indexOf(choice))}
                    onClick={() => pick(choice)}
                  >
                    <span className="team-avatar" aria-hidden="true">
                      {owner.slice(0, 1).toUpperCase()}
                    </span>
                    <span className="switcher-name">{nameParts(choice.repository).name}</span>
                    {choosing === choice.id ? (
                      <span className="button-spinner" aria-hidden="true" />
                    ) : choice.id === connectedId ? (
                      <IconCheck size={16} aria-hidden="true" />
                    ) : null}
                  </div>
                ))}
              </div>
            ))}
          </div>
          {repositories === null ? (
            <p className="switcher-message">Loading repositories…</p>
          ) : shown.length === 0 ? (
            <p className="switcher-message" role="status">
              {failed ?? (repositories.length === 0 ? "Sign in with GitHub to list your repositories." : `No repository matches “${query}”.`)}
            </p>
          ) : null}
          {error ? (
            <p className="switcher-message switcher-error" role="alert">
              {error}
            </p>
          ) : null}
          <div className="switcher-actions">
            <a href={apiUrl("github/connect")}>
              <IconRefresh size={16} />
              {repositories?.length === 0 ? "Sign in with GitHub" : "Refresh list"}
            </a>
            <a href={apiUrl("github/install")}>
              <IconPlus size={16} />
              Add repository
            </a>
          </div>
        </div>
      ) : null}
    </div>
  );
}
