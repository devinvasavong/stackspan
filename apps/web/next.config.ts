import type { NextConfig } from "next";

/**
 * The Rust API (services/api), served under this app's own origin at /api.
 * The session cookie then belongs to the dashboard's site, so browsers that
 * block or partition cross-site cookies still send it. Locally the API runs
 * on :8787; deployed, Terraform sets STACKSPAN_API_URL to the API Gateway URL.
 * Read when the app is built.
 */
const apiOrigin = (process.env.STACKSPAN_API_URL ?? "http://localhost:8787").replace(/\/+$/, "");

const nextConfig: NextConfig = {
  turbopack: {
    root: process.cwd(),
  },
  async rewrites() {
    return [{ source: "/api/:path*", destination: `${apiOrigin}/:path*` }];
  },
};

export default nextConfig;
