"use client";

import Link from "next/link";
import { useEffect, useState } from "react";
import { api, type Session } from "@/lib/api";
import { routes } from "@/lib/routes";
import { Card } from "../ui/card";

/** Who is signed in and to which repository; the session lives in an HttpOnly cookie. */
export function ConnectionCard() {
  const [session, setSession] = useState<Session | null | undefined>(undefined);
  useEffect(() => {
    void api.session().then((r) => setSession(r.ok ? r.data : null));
  }, []);

  const expires = (s: Session) =>
    new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" }).format(new Date(s.expires_at * 1000));

  return (
    <Card
      title="Connection"
      id="connection"
      actions={
        <Link className="button button-secondary button-sm" href={session ? routes.repositories : routes.connectRepository}>
          {session ? "Repositories" : "Connect a repository"}
        </Link>
      }
    >
      {session === undefined ? (
        <p className="muted" role="status">
          Loading…
        </p>
      ) : session === null ? (
        <p className="muted">No repository is connected in this browser.</p>
      ) : (
        <dl className="detail-list">
          <dt>Repository</dt>
          <dd className="mono">{session.repository}</dd>
          <dt>Default branch</dt>
          <dd className="mono">{session.default_branch}</dd>
          <dt>Signed in as</dt>
          <dd>{session.login}</dd>
          <dt>Session ends</dt>
          <dd>{expires(session)}</dd>
        </dl>
      )}
    </Card>
  );
}
