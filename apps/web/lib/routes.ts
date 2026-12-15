/** Every dashboard path in one place. Link with these, never with string literals. */
const base = "/dashboard";

export const routes = {
  home: "/",
  overview: base,
  runs: `${base}/runs`,
  run: (id: string) => `${base}/runs/${id}`,
  audit: `${base}/audit`,
  policy: `${base}/policy`,
  tools: `${base}/tools`,
  previews: `${base}/previews`,
  previewTarget: `${base}/previews/target`,
  repositories: `${base}/repositories`,
  connectRepository: `${base}/repositories/connect`,
  integrations: `${base}/integrations`,
  demo: `${base}/demo`,
  emulator: `${base}/emulator`,
  usage: `${base}/usage`,
  settings: `${base}/settings`,
} as const;

/** Path of an API route, e.g. apiUrl("github/install"). The API is proxied at /api (see next.config.ts). */
export const apiUrl = (path: string) => `/api/${path.replace(/^\/+/, "")}`;
