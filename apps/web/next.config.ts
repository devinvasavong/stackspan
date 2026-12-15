import type { NextConfig } from "next";

/**
 * The Rust API (services/api), served under this app's own origin at /api.
 * The session cookie then belongs to the dashboard's site, so browsers that
 * block or partition cross-site cookies still send it. Locally the API runs
 * on :8787; deployed, set STACKSPAN_API_URL to the API Gateway URL.
 * Read when the app is built.
 */
const apiOrigin = (process.env.STACKSPAN_API_URL ?? "http://localhost:8787").replace(/\/+$/, "");

// The AWS Emulator page reads the local emulator through a local API. Against
// a deployed API it has nothing to show, so lib/nav.ts leaves it out.
const localApi = ["localhost", "127.0.0.1", "[::1]"].includes(new URL(apiOrigin).hostname);

const nextConfig: NextConfig = {
  env: { LOCAL_API: localApi ? "1" : "" },
  turbopack: {
    root: process.cwd(),
  },
  // The dashboard moved under /dashboard when the landing page took /. Old
  // links and bookmarks still land on the right page. The demo's recordings
  // (/demo/recordings/<x>.json in public/) are files, not pages, so the demo
  // redirects name only the page paths.
  async redirects() {
    const moved = ["runs", "audit", "policy", "tools", "previews", "repositories", "integrations", "emulator", "usage", "settings"];
    return [
      ...moved.flatMap((page) => [
        { source: `/${page}`, destination: `/dashboard/${page}`, permanent: false },
        { source: `/${page}/:path*`, destination: `/dashboard/${page}/:path*`, permanent: false },
      ]),
      { source: "/demo", destination: "/dashboard/demo", permanent: false },
      { source: "/demo/runs/:runId", destination: "/dashboard/demo/runs/:runId", permanent: false },
      { source: "/demo/recordings/:scenario([a-z])", destination: "/dashboard/demo/recordings/:scenario", permanent: false },
    ];
  },
  async rewrites() {
    return [{ source: "/api/:path*", destination: `${apiOrigin}/:path*` }];
  },
};

export default nextConfig;
