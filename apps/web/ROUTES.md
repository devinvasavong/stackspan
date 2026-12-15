# Dashboard routes

Every page reads sample data from `lib/sample-data.ts`, typed by `lib/types.ts` (PRD §12). To wire a page to the backend, replace its sample import with the API call in the table and keep the same type. Link with `routes` from `lib/routes.ts`; add new nav items in `lib/nav.ts`.

| Route | File | Purpose | API (PRD §11) | Requirements |
| --- | --- | --- | --- | --- |
| `/` | `app/page.tsx` | Public landing page; styles in `app/landing.css`, light only | — | — |
| `/dashboard` | `app/dashboard/page.tsx` | KPIs, recent runs, policy, previews, usage | `GET /runs`, `GET /repositories/:id/policies` | — |
| `/dashboard/runs` | `app/dashboard/runs/page.tsx` | Run history; `?status=active\|ready\|blocked` | `GET /runs` | §6.4 |
| `/dashboard/runs/[runId]` | `app/dashboard/runs/[runId]/page.tsx` | Release workspace: details, graph, revisions, policy evaluation, evidence, log, limits, approval | `GET /runs/:id`, `GET /runs/:id/events`, `POST /runs/:id/cancel`, `POST /runs/:id/approval` | FR-06–15 |
| `/dashboard/audit` | `app/dashboard/audit/page.tsx` | Requested and permitted actions | `GET /runs/:id/events` (aggregate) | FR-15 |
| `/dashboard/policy` | `app/dashboard/policy/page.tsx` | Policy editor and versions | `GET`/`POST /repositories/:id/policies` | FR-04, §6.3 |
| `/dashboard/tools` | `app/dashboard/tools/page.tsx` | Allowlisted tool catalog | static | §10 |
| `/dashboard/previews` | `app/dashboard/previews/page.tsx` | Preview health and provenance | run records | FR-12 |
| `/dashboard/repositories` | `app/dashboard/repositories/page.tsx` | Connected repositories and missing templates | `GET /repositories` | FR-01 |
| `/dashboard/repositories/connect` | `app/dashboard/repositories/connect/page.tsx` | Onboarding steps | `POST /repositories` | §6.1 |
| `/dashboard/integrations` | `app/dashboard/integrations/page.tsx` | GitHub, Amplify, Bedrock, Step Functions, CloudWatch | — | — |
| `/dashboard/demo` | `app/dashboard/demo/page.tsx` | Public scenarios A, B, C | `POST /demo/runs`, `GET /demo/runs/:id` | FR-16 |
| `/dashboard/usage` | `app/dashboard/usage/page.tsx` | Quotas and cost | — | FR-17, §16 |
| `/dashboard/settings` | `app/dashboard/settings/page.tsx` | Workspace, members, retention | — | — |

The old top-level paths (`/runs`, `/policy`, `/demo` and so on) redirect to `/dashboard/...` in `next.config.ts`.

Placeholders with no handler yet: search, workspace switcher, date range, Launch, Cancel run, Approve, Connect/Manage, Save in settings. The policy form validates but does not save.

## Building a new page

```tsx
// app/dashboard/example/page.tsx
import { Card } from "@/components/ui/card";
import { PageHeader } from "@/components/ui/page-header";
import { Status } from "@/components/ui/status";

export default function ExamplePage() {
  return (
    <>
      <PageHeader title="Example" actions={<button className="button button-primary">Primary action</button>} />
      <Card title="Section" id="section" flush>
        <ul className="list">
          <li>
            <div className="list-main">
              <span className="list-title">Item</span>
              <span className="list-sub">Detail</span>
            </div>
            <Status tone="success" label="Passed" />
          </li>
        </ul>
      </Card>
    </>
  );
}
```

- One `button-primary` per page; everything else is `button-secondary`.
- Show status with `<Status>` (icon plus label), never color alone. Status vocabularies live in `lib/status.ts`.
- Tables go inside `.table-scroll` with `role="region"`, an `aria-label` and `tabIndex={0}`.

## Design tokens

Tokens are in `app/styles/tokens.css`; components use only the semantic `--color-*` tokens. Colors follow the Databricks product UI: a frame (sidebar and top bar) around an inset content panel that scrolls on its own.

| Role | Light | Dark |
| --- | --- | --- |
| Frame | `#F5F7F9` | `#1F272B` |
| Panel and cards | White | `#11171C` |
| Text | `#11171C` | `#E8ECEF` |
| Primary action, selected nav, links | Blue `#2272B4` | Blue `#2272B4` (links `#6CB4F5`) |
| Brand mark, agent-added nodes | Lava `#FF3621` | `#FF5F46` |

Theme: `data-theme` on `<html>`, set before paint by `lib/theme-script.ts`. The preference (Match system, Light, Dark) is saved in localStorage; change it with the top bar toggle or Settings → Appearance. Use `useTheme()` from `lib/theme.ts` in client components.

Type is DM Sans (content 14px, headings 16–24px semibold) and DM Mono for code. All text tokens measure at least 4.5:1 on every background they're used on; status fills, control borders and the focus ring measure at least 3:1.
