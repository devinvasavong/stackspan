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

/** The Rust API (services/api). Locally it runs on :8787; deployed, Terraform sets the base URL. */
const apiBase = process.env.NEXT_PUBLIC_API_BASE_URL ?? "http://localhost:8787/";

/** Absolute URL of an API route, e.g. apiUrl("github/install"). */
export const apiUrl = (path: string) => new URL(path, apiBase.endsWith("/") ? apiBase : `${apiBase}/`).toString();
