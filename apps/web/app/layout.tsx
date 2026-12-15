import type { Metadata, Viewport } from "next";
import { DM_Mono, DM_Sans } from "next/font/google";
import { themeScript } from "@/lib/theme-script";
import "./styles/tokens.css";
import "./styles/base.css";
import "./styles/components.css";
import "./styles/pages.css";

const sans = DM_Sans({ subsets: ["latin"], variable: "--font-sans", display: "swap" });
// next/font only derives fallbacks from Arial, a proportional face, so DM Mono gets
// its own monospace fallbacks in tokens.css, sized to its 0.6em advance.
const mono = DM_Mono({ subsets: ["latin"], weight: ["400", "500"], variable: "--font-mono", display: "swap", adjustFontFallback: false });

export const metadata: Metadata = {
  // Link previews need absolute image addresses (opengraph-image.png).
  metadataBase: new URL("https://stackspan.amplify.app"),
  title: { default: "Stackspan", template: "%s · Stackspan" },
  description: "Policy-gated release control for small teams.",
};

export const viewport: Viewport = {
  themeColor: [
    { media: "(prefers-color-scheme: light)", color: "#F5F7F9" },
    { media: "(prefers-color-scheme: dark)", color: "#1F272B" },
  ],
};

export default function RootLayout({ children }: Readonly<{ children: React.ReactNode }>) {
  return (
    // data-theme is set before paint by themeScript, so server and client markup differ on <html> only.
    <html lang="en" className={`${sans.variable} ${mono.variable}`} suppressHydrationWarning>
      <head>
        <script dangerouslySetInnerHTML={{ __html: themeScript }} />
      </head>
      <body>{children}</body>
    </html>
  );
}
