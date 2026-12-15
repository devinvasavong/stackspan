import type { SVGProps } from "react";
import type { NavIcon } from "@/lib/nav";

export type IconProps = SVGProps<SVGSVGElement> & { size?: number };

function svg({ size = 16, ...props }: IconProps) {
  return {
    width: size,
    height: size,
    viewBox: "0 0 24 24",
    fill: "none",
    stroke: "currentColor",
    strokeWidth: 1.75,
    strokeLinecap: "round" as const,
    strokeLinejoin: "round" as const,
    "aria-hidden": true,
    focusable: false,
    ...props,
  };
}

export const IconOverview = (p: IconProps) => (
  <svg {...svg(p)}><rect x="3.5" y="3.5" width="7" height="7" rx="1.5" /><rect x="13.5" y="3.5" width="7" height="7" rx="1.5" /><rect x="3.5" y="13.5" width="7" height="7" rx="1.5" /><rect x="13.5" y="13.5" width="7" height="7" rx="1.5" /></svg>
);
export const IconRuns = (p: IconProps) => (
  <svg {...svg(p)}><circle cx="12" cy="12" r="8.5" /><path d="m10 8.5 5 3.5-5 3.5z" /></svg>
);
export const IconAudit = (p: IconProps) => (
  <svg {...svg(p)}><path d="M9 6h11M9 12h11M9 18h11M4.5 6h.01M4.5 12h.01M4.5 18h.01" /></svg>
);
export const IconShield = (p: IconProps) => (
  <svg {...svg(p)}><path d="M12 3 4.5 6v5.5c0 4.5 3.2 8 7.5 9.5 4.3-1.5 7.5-5 7.5-9.5V6z" /></svg>
);
export const IconTool = (p: IconProps) => (
  <svg {...svg(p)}><path d="M14.5 6.5a4 4 0 0 0-5.3 5.3L4 17l3 3 5.2-5.2a4 4 0 0 0 5.3-5.3l-2.5 2.5-2.5-.5-.5-2.5z" /></svg>
);
export const IconGlobe = (p: IconProps) => (
  <svg {...svg(p)}><circle cx="12" cy="12" r="8.5" /><path d="M3.5 12h17M12 3.5c2.5 2.7 3.5 5.5 3.5 8.5s-1 5.8-3.5 8.5c-2.5-2.7-3.5-5.5-3.5-8.5s1-5.8 3.5-8.5" /></svg>
);
export const IconRepo = (p: IconProps) => (
  <svg {...svg(p)}><path d="M5 18.5V5.5a2 2 0 0 1 2-2h12v13H7a2 2 0 0 0-2 2 2 2 0 0 0 2 2h12" /></svg>
);
export const IconPlug = (p: IconProps) => (
  <svg {...svg(p)}><path d="M9 3.5v4M15 3.5v4M6.5 7.5h11v3a5.5 5.5 0 0 1-11 0zM12 16v4.5" /></svg>
);
export const IconFlask = (p: IconProps) => (
  <svg {...svg(p)}><path d="M9.5 3.5h5M10.5 3.5v5.5L5 18.5a1.5 1.5 0 0 0 1.3 2h11.4a1.5 1.5 0 0 0 1.3-2L13.5 9V3.5M7.5 14.5h9" /></svg>
);
export const IconDatabase = (p: IconProps) => (
  <svg {...svg(p)}><ellipse cx="12" cy="5.5" rx="8" ry="3" /><path d="M4 5.5v13c0 1.7 3.6 3 8 3s8-1.3 8-3v-13M4 12c0 1.7 3.6 3 8 3s8-1.3 8-3" /></svg>
);
export const IconGauge = (p: IconProps) => (
  <svg {...svg(p)}><path d="M4 17a8.5 8.5 0 1 1 16 0" /><path d="m12 13 4-4" /></svg>
);
export const IconSettings = (p: IconProps) => (
  <svg {...svg(p)}><circle cx="12" cy="12" r="3" /><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z" /></svg>
);
export const IconSearch = (p: IconProps) => (
  <svg {...svg(p)}><circle cx="11" cy="11" r="7" /><path d="m20 20-3.5-3.5" /></svg>
);
export const IconRefresh = (p: IconProps) => (
  <svg {...svg(p)}><path d="M20 7v5h-5M4 17v-5h5" /><path d="M5.6 9a7 7 0 0 1 11.6-2L20 12M4 12l2.8 5a7 7 0 0 0 11.6-2" /></svg>
);
export const IconChevronRight = (p: IconProps) => (
  <svg {...svg(p)}><path d="m9 6 6 6-6 6" /></svg>
);
export const IconSelector = (p: IconProps) => (
  <svg {...svg(p)}><path d="m8 9 4-4 4 4M8 15l4 4 4-4" /></svg>
);
export const IconBranch = (p: IconProps) => (
  <svg {...svg(p)}><circle cx="6" cy="5.5" r="2" /><circle cx="6" cy="18.5" r="2" /><circle cx="18" cy="8" r="2" /><path d="M6 7.5v9M18 10c0 4-6 3-12 6.5" /></svg>
);
export const IconCommit = (p: IconProps) => (
  <svg {...svg(p)}><circle cx="12" cy="12" r="3.5" /><path d="M3 12h5.5M15.5 12H21" /></svg>
);
export const IconCheck = (p: IconProps) => (
  <svg {...svg(p)}><path d="m5 12.5 4.5 4.5L19 7.5" /></svg>
);
export const IconX = (p: IconProps) => (
  <svg {...svg(p)}><path d="M6 6l12 12M18 6 6 18" /></svg>
);
export const IconMinus = (p: IconProps) => (
  <svg {...svg(p)}><path d="M6 12h12" /></svg>
);
export const IconClock = (p: IconProps) => (
  <svg {...svg(p)}><circle cx="12" cy="12" r="8.5" /><path d="M12 7.5V12l3 2" /></svg>
);
export const IconLock = (p: IconProps) => (
  <svg {...svg(p)}><rect x="5" y="10.5" width="14" height="10" rx="2" /><path d="M8 10.5V8a4 4 0 0 1 8 0v2.5" /></svg>
);
export const IconExternal = (p: IconProps) => (
  <svg {...svg(p)}><path d="M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5" /></svg>
);
export const IconMore = (p: IconProps) => (
  <svg {...svg(p)} strokeWidth={2.5}><path d="M5 12h.01M12 12h.01M19 12h.01" /></svg>
);
export const IconCalendar = (p: IconProps) => (
  <svg {...svg(p)}><rect x="4" y="5" width="16" height="15.5" rx="2" /><path d="M4 10h16M8.5 3v4M15.5 3v4" /></svg>
);
export const IconPlay = (p: IconProps) => (
  <svg {...svg(p)}><path d="M7 5v14l11-7z" /></svg>
);
export const IconPlus = (p: IconProps) => (
  <svg {...svg(p)}><path d="M12 5v14M5 12h14" /></svg>
);
export const IconFile = (p: IconProps) => (
  <svg {...svg(p)}><path d="M14 3.5H7a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8.5z" /><path d="M14 3.5v5h5M9 13h6M9 16.5h4" /></svg>
);
export const IconUser = (p: IconProps) => (
  <svg {...svg(p)}><circle cx="12" cy="8" r="3.5" /><path d="M5 20a7 7 0 0 1 14 0" /></svg>
);

export const IconSun = (p: IconProps) => (
  <svg {...svg(p)}><circle cx="12" cy="12" r="4" /><path d="M12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M5.3 18.7l1.4-1.4M17.3 6.7l1.4-1.4" /></svg>
);
export const IconMoon = (p: IconProps) => (
  <svg {...svg(p)}><path d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z" /></svg>
);

const navIcons: Record<NavIcon, (p: IconProps) => React.JSX.Element> = {
  overview: IconOverview,
  runs: IconRuns,
  audit: IconAudit,
  policy: IconShield,
  tools: IconTool,
  previews: IconGlobe,
  repositories: IconRepo,
  integrations: IconPlug,
  demo: IconFlask,
  emulator: IconDatabase,
  usage: IconGauge,
  settings: IconSettings,
};

export function NavIconFor({ name, ...props }: IconProps & { name: NavIcon }) {
  const Icon = navIcons[name];
  return <Icon {...props} />;
}
export const IconInfo = (p: IconProps) => (
  <svg {...svg(p)}><circle cx="12" cy="12" r="9" /><path d="M12 11v5M12 8h.01" /></svg>
);
export const IconAlert = (p: IconProps) => (
  <svg {...svg(p)}><path d="M10.3 4.2 2.6 17.5A2 2 0 0 0 4.3 20.5h15.4a2 2 0 0 0 1.7-3L13.7 4.2a2 2 0 0 0-3.4 0Z" /><path d="M12 10v4M12 17h.01" /></svg>
);
