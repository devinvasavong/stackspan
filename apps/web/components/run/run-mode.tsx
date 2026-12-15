"use client";

import { createContext, useContext } from "react";
import { routes } from "@/lib/routes";

/**
 * Where a run's views link, and whether they may act. The dashboard links to
 * its run pages and offers decisions; the public demo links to demo pages
 * and only shows.
 */
export type RunMode = {
  href: (runId: string) => string;
  readOnly: boolean;
  /** Where the tabs link, when not to the run's own page (a recording). */
  tabBase?: string;
};

export const RunModeContext = createContext<RunMode>({ href: routes.run, readOnly: false });

export const useRunMode = () => useContext(RunModeContext);
