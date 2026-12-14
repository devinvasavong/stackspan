/** Every dashboard path in one place. Link with these, never with string literals. */
export const routes = {
  overview: "/",
  runs: "/runs",
  run: (id: string) => `/runs/${id}`,
  audit: "/audit",
  policy: "/policy",
  tools: "/tools",
  previews: "/previews",
  repositories: "/repositories",
  connectRepository: "/repositories/connect",
  integrations: "/integrations",
  demo: "/demo",
  usage: "/usage",
  settings: "/settings",
} as const;
