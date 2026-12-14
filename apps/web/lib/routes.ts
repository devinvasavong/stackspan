/** Every dashboard path in one place. Link with these, never with string literals. */
export const routes = {
  overview: "/",
  runs: "/runs",
  run: (id: string) => `/runs/${id}`,
  audit: "/audit",
  policy: "/policy",
  tools: "/tools",
  previews: "/previews",
  previewTarget: "/previews/target",
  repositories: "/repositories",
  connectRepository: "/repositories/connect",
  integrations: "/integrations",
  demo: "/demo",
  emulator: "/emulator",
  usage: "/usage",
  settings: "/settings",
} as const;

/** Path of an API route, e.g. apiUrl("github/install"). The API is proxied at /api (see next.config.ts). */
export const apiUrl = (path: string) => `/api/${path.replace(/^\/+/, "")}`;
