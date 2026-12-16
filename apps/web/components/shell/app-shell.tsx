"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { isCurrent, navigation, pagelessPaths, segmentLabels } from "@/lib/nav";
import { routes } from "@/lib/routes";
import { api, type Session } from "@/lib/api";
import { Logo } from "../brand/logo";
import { NavIconFor } from "../icons";
import { RepositorySwitcher } from "./repository-switcher";
import { ThemeToggle } from "../theme/theme-controls";

export function AppShell({ children }: { children: ReactNode }) {
  const pathname = usePathname();
  const [menuOpen, setMenuOpen] = useState(false);
  const menuButton = useRef<HTMLButtonElement>(null);
  const sidebar = useRef<HTMLElement>(null);
  const [compact, setCompact] = useState(false);
  // The connected repository and who connected it, or null when none is.
  const [session, setSession] = useState<Session | null | undefined>(undefined);
  useEffect(() => {
    api.session().then((result) => setSession(result.ok ? result.data : null));
  }, [pathname]);

  // Below the sidebar breakpoint, the sidebar is an overlay menu.
  useEffect(() => {
    const query = window.matchMedia("(max-width: 860px)");
    const update = () => setCompact(query.matches);
    update();
    query.addEventListener("change", update);
    return () => query.removeEventListener("change", update);
  }, []);

  // Close the mobile menu on navigation.
  useEffect(() => setMenuOpen(false), [pathname]);

  useEffect(() => {
    if (!menuOpen) return;
    sidebar.current?.querySelector<HTMLElement>("a, button")?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setMenuOpen(false);
        menuButton.current?.focus();
      }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [menuOpen]);

  return (
    <div className="shell" data-menu-open={menuOpen || undefined}>
      <a className="skip-link" href="#main">
        Skip to content
      </a>

      <aside className="sidebar" id="sidebar" ref={sidebar} aria-label="Main" inert={compact && !menuOpen}>
        <Link className="brand" href={routes.overview}>
          <Logo height={26} />
        </Link>

        <nav className="nav" aria-label="Primary">
          {navigation.map((group, index) => (
            <div className={`nav-group${group.end ? " nav-group-end" : ""}`} key={group.heading ?? index}>
              {group.heading && <h2 className="nav-heading">{group.heading}</h2>}
              <ul>
                {group.items.map((item) => {
                  const current = isCurrent(pathname, item.href);
                  return (
                    <li key={item.href}>
                      <Link className="nav-link" href={item.href} aria-current={current ? "page" : undefined}>
                        <NavIconFor name={item.icon} size={16} />
                        <span>{item.label}</span>
                      </Link>
                    </li>
                  );
                })}
              </ul>
            </div>
          ))}
        </nav>

        <div className="sidebar-user">
          {session ? (
            <>
              <span className="avatar" aria-hidden="true">
                {session.login.slice(0, 1).toUpperCase()}
              </span>
              <span className="sidebar-user-name">{session.login}</span>
            </>
          ) : session === null ? (
            <Link className="sidebar-user-name text-link" href={routes.connectRepository}>
              Connect a repository
            </Link>
          ) : null}
        </div>
      </aside>

      <button className="scrim" type="button" tabIndex={-1} aria-hidden="true" onClick={() => setMenuOpen(false)} />

      <div className="main-column">
        <header className="topbar">
          <button
            ref={menuButton}
            className="icon-button menu-button"
            type="button"
            aria-expanded={menuOpen}
            aria-controls="sidebar"
            aria-label="Menu"
            onClick={() => setMenuOpen((open) => !open)}
          >
            <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" aria-hidden="true" focusable="false">
              <path d="M4 7h16M4 12h16M4 17h16" />
            </svg>
          </button>
          <Breadcrumbs pathname={pathname} session={session ?? null} />
          <div className="topbar-end">
            {pathname === routes.emulator ? <span className="badge badge-outline">Local emulator · read-only</span> : null}
            <ThemeToggle />
          </div>
        </header>

        <main className="panel" id="main" tabIndex={-1}>
          <div className="content">{children}</div>
        </main>
      </div>
    </div>
  );
}

function Breadcrumbs({ pathname, session }: { pathname: string; session: Session | null }) {
  const repository = session?.repository ?? null;
  const segments = pathname.split("/").filter(Boolean);
  // The public demo runs on its own repository, whatever this browser is connected to.
  const demo = isCurrent(pathname, routes.demo);
  const workspace = demo ? "Public demo" : (repository ?? "No repository");
  const items = navigation.flatMap((group) => group.items);
  const crumbs = segments
    .map((segment, index) => {
      const href = `/${segments.slice(0, index + 1).join("/")}`;
      const label = items.find((item) => item.href === href)?.label ?? segmentLabels[segment] ?? decodeURIComponent(segment);
      return { href, label };
    })
    .filter((crumb) => !pagelessPaths.has(crumb.href));

  return (
    <nav className="breadcrumbs" aria-label="Breadcrumb">
      <ol>
        <li>
          <Link className="workspace" href={demo ? routes.demo : routes.repositories}>
            <span className="team-avatar" aria-hidden="true">
              {demo ? "D" : (repository ?? "?").slice(0, 1).toUpperCase()}
            </span>
            <span className={`workspace-name${demo ? "" : repository ? " mono" : " muted"}`}>{workspace}</span>
          </Link>
          {demo ? null : <RepositorySwitcher connectedId={session?.repository_id ?? null} />}
        </li>
        {crumbs.length === 0 ? (
          <li>
            <span aria-current="page">Overview</span>
          </li>
        ) : (
          crumbs.map((crumb, index) => (
            <li key={crumb.href}>
              {index === crumbs.length - 1 ? (
                <span aria-current="page" className={/^\d{13}-[0-9a-f]{7}$/.test(crumb.label) ? "mono" : undefined}>
                  {crumb.label}
                </span>
              ) : (
                <Link href={crumb.href}>{crumb.label}</Link>
              )}
            </li>
          ))
        )}
      </ol>
    </nav>
  );
}
