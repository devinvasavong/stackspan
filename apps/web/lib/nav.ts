import { routes } from "./routes";

export type NavIcon =
  | "overview"
  | "runs"
  | "audit"
  | "policy"
  | "tools"
  | "previews"
  | "repositories"
  | "integrations"
  | "demo"
  | "emulator"
  | "usage"
  | "settings";

export type NavItem = { label: string; href: string; icon: NavIcon };
export type NavGroup = { heading?: string; items: NavItem[]; end?: boolean };

/** Whether the dashboard talks to a local API (set in next.config.ts). Only then is there an emulator to inspect. */
export const showEmulator = process.env.LOCAL_API === "1";

export const navigation: NavGroup[] = [
  {
    items: [
      { label: "Overview", href: routes.overview, icon: "overview" },
      { label: "Runs", href: routes.runs, icon: "runs" },
      { label: "Audit log", href: routes.audit, icon: "audit" },
    ],
  },
  {
    heading: "Release",
    items: [
      { label: "Policy", href: routes.policy, icon: "policy" },
      { label: "Tool catalog", href: routes.tools, icon: "tools" },
      { label: "Previews", href: routes.previews, icon: "previews" },
    ],
  },
  {
    heading: "Connect",
    items: [
      { label: "Repositories", href: routes.repositories, icon: "repositories" },
      { label: "Integrations", href: routes.integrations, icon: "integrations" },
      { label: "Demo scenarios", href: routes.demo, icon: "demo" },
      ...(showEmulator ? [{ label: "AWS Emulator", href: routes.emulator, icon: "emulator" } as const] : []),
    ],
  },
  {
    end: true,
    items: [
      { label: "Usage", href: routes.usage, icon: "usage" },
      { label: "Settings", href: routes.settings, icon: "settings" },
    ],
  },
];

/** Labels for breadcrumb segments that are not top-level nav items. */
export const segmentLabels: Record<string, string> = {
  connect: "Connect",
  target: "Preview target",
};

/** Path prefixes with no page of their own: left out of breadcrumbs. */
export const pagelessPaths = new Set([routes.overview, `${routes.demo}/runs`, `${routes.demo}/recordings`]);

export function isCurrent(pathname: string, href: string) {
  if (href === routes.overview) return pathname === href;
  return pathname === href || pathname.startsWith(`${href}/`);
}
