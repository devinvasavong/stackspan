import { ArrowRight, Hammer, HeartPulse, ListChecks, PackageSearch } from "lucide-react";
import type { Metadata } from "next";
import Link from "next/link";
import type { ReactNode } from "react";
import { Faq } from "@/components/landing/faq";
import { Tabs } from "@/components/landing/tabs";
import { ActivityCard, ApproveDemo, ClientStage, GateBlockedCard, PolicyCard, ReplanDemo } from "@/components/stage";
import { demoScenarios } from "@/lib/demo";
import { routes } from "@/lib/routes";
import "./landing.css";

export const metadata: Metadata = {
  title: { absolute: "Stackspan: release control for pull requests" },
  description:
    "Stackspan plans the checks each pull request needs, runs them in GitHub Actions, and holds the release until they pass and a maintainer approves.",
};

const REPOSITORY = "https://github.com/devinvasavong/stackspan";
const DEMO_REPOSITORY = "https://github.com/devinvasavong/stackspan-demo";
const LICENSE = `${REPOSITORY}/blob/main/LICENSE.md`;

const STACK = ["Amplify", "Lambda", "DynamoDB", "SQS", "S3", "Bedrock", "GitHub Actions"];

const CARD = 560 / 340;
const DEMO = 720 / 400;

const FEATURES: { id: string; tab: string; title: string; body: string; cta: string; href: string; scene: ReactNode; ratio: number }[] = [
  {
    id: "planning",
    tab: "Planning",
    title: "Plans that follow the evidence",
    body: "A dropped column adds a data migration check. The run keeps every revision and the reason for it.",
    cta: "View runs",
    href: routes.runs,
    scene: <ActivityCard />,
    ratio: CARD,
  },
  {
    id: "policy",
    tab: "Policy",
    title: "Numbered versions of your release rules",
    body: "Start from stackspan.policy.yml. Saved versions never change, and each run records the one it used.",
    cta: "Open the policy editor",
    href: routes.policy,
    scene: <PolicyCard />,
    ratio: CARD,
  },
  {
    id: "gate",
    tab: "Release gate",
    title: "No override for a failed check",
    body: "The gate is deterministic Rust. If a required check fails, the run stays blocked.",
    cta: "Try the demo",
    href: routes.demo,
    scene: <GateBlockedCard />,
    ratio: CARD,
  },
  {
    id: "approval",
    tab: "Approval",
    title: "Approval for one exact commit",
    body: "A maintainer approves the commit, plan and policy version together. A new push cancels it.",
    cta: "Open the audit log",
    href: routes.audit,
    scene: <ApproveDemo />,
    ratio: DEMO,
  },
];

/** The four checks every run needs under templates/repository/stackspan.policy.yml. */
const CHECKS = [
  { name: "Build", body: "Builds the exact commit and records the artifact digest.", Icon: Hammer },
  { name: "Unit tests", body: "Runs your test suite on the exact commit.", Icon: ListChecks },
  { name: "Dependency scan", body: "Fails on known high-severity advisories.", Icon: PackageSearch },
  { name: "Preview health", body: "Requests the health path on the Amplify preview.", Icon: HeartPulse },
];

const REQUIRED = CHECKS.map((check) => ({ name: check.name, note: "Every change" }));

const OUTCOMES: Record<(typeof demoScenarios)[number]["id"], { title: string; stat: string; label: string; checks: { name: string; note: string; tone?: "added" | "failed" }[] }> = {
  a: { title: "Waits for approval", stat: "4", label: "required checks, then a maintainer's approval", checks: REQUIRED },
  b: {
    title: "Adds a check partway through",
    stat: "4 → 7",
    label: "required checks by the second plan revision",
    checks: [
      ...REQUIRED,
      { name: "Integration tests", note: "Checkout API changed", tone: "added" },
      { name: "Migration compatibility", note: "Schema changed", tone: "added" },
      { name: "Data migration", note: "Column dropped", tone: "added" },
    ],
  },
  c: {
    title: "Stays blocked",
    stat: "1",
    label: "failed check, so the release stays blocked",
    checks: REQUIRED.map((check) => (check.name === "Dependency scan" ? { ...check, note: "Failed", tone: "failed" as const } : check)),
  },
};

/** Server defaults in services/api/src/limits.rs. */
const LIMITS = [
  { value: "60", label: "GitHub Actions checks per repository, per day" },
  { value: "25", label: "model calls per repository, per day" },
  { value: "2", label: "runs executing at once in a repository" },
];

const BOUNDARIES = [
  {
    name: "Production",
    file: "stackspan.policy.yml",
    code: "release:\n  environment: preview",
    title: "Stackspan deploys previews. Production releases stay in your own process.",
    link: "See preview deployments",
    href: routes.previews,
  },
  {
    name: "Credentials",
    file: "stackspan-preview.yml",
    code: "permissions:\n  id-token: write",
    title: "GitHub OIDC gives preview deploys short-lived AWS credentials. No access keys are stored.",
    link: "See the preview target",
    href: routes.previewTarget,
  },
];

const STEPS = [
  { label: "Analyze", title: "Read the changed files and match them to your policy" },
  { label: "Plan", title: "Choose the required checks, plus any the model proposes" },
  { label: "Run", title: "Dispatch fixed workflows from your default branch" },
  { label: "Approve", title: "Ask a maintainer, then store the evidence manifest in S3" },
];

const QUESTIONS = [
  {
    question: "What does the model do?",
    answer: "Amazon Bedrock can propose checks from a fixed catalog. It can't remove a required check, write a command or approve a release. Without a model, the policy plans the run alone.",
  },
  {
    question: "What GitHub access does it need?",
    answer: "Read access to contents, variables, pull requests and metadata, and write access to Actions so it can start workflows. You choose which repositories to install it on.",
  },
  {
    question: "Who can approve a release?",
    answer: "Anyone with the Maintain or Admin role on the repository. Stackspan checks the role with GitHub at the time of approval.",
  },
  {
    question: "What does the demo run?",
    answer: "One of three pull requests in a public sample repository, through the same pipeline a connected repository uses. You don't need an account. Launches are capped each day.",
  },
  {
    question: "Can I use it at work?",
    answer: "The source is public under the PolyForm Noncommercial License 1.0.0. Commercial use needs a separate license.",
  },
];

const FOOTER = [
  {
    title: "Product",
    links: [
      { label: "Dashboard", href: routes.overview },
      { label: "Runs", href: routes.runs },
      { label: "Policy", href: routes.policy },
      { label: "Audit log", href: routes.audit },
    ],
  },
  {
    title: "Get started",
    links: [
      { label: "Live demo", href: routes.demo },
      { label: "Connect a repository", href: routes.connectRepository },
      { label: "How it works", href: "#how" },
    ],
  },
  {
    title: "Source",
    links: [
      { label: "Stackspan on GitHub", href: REPOSITORY },
      { label: "Demo repository", href: DEMO_REPOSITORY },
      { label: "License", href: LICENSE },
    ],
  },
];

function Brand() {
  return (
    <>
      <span className="ln-brand-mark" aria-hidden="true">
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.75" strokeLinecap="round" strokeLinejoin="round" focusable="false">
          <path d="M5 19 12 5l7 14M8.5 13h7" />
        </svg>
      </span>
      Stackspan
    </>
  );
}

function Arrow() {
  return <ArrowRight size={16} strokeWidth={1.75} aria-hidden="true" />;
}

export default function LandingPage() {
  return (
    <div className="landing">
      <a className="skip-link" href="#main">
        Skip to content
      </a>
      <header className="ln-header">
        <div className="ln-header-inner">
          <Link className="ln-brand" href={routes.home}>
            <Brand />
          </Link>
          <nav className="ln-nav" aria-label="Main">
            <a href="#product">Product</a>
            <a href="#scenarios">Scenarios</a>
            <a href="#how">How it works</a>
            <a href="#questions">Questions</a>
          </nav>
          <div className="ln-header-actions">
            <a className="ln-link-quiet" href={REPOSITORY}>
              GitHub
            </a>
            <Link className="ln-link-quiet" href={routes.overview}>
              Dashboard
            </Link>
            <Link className="ln-button ln-button-accent" href={routes.demo}>
              Try Stackspan
            </Link>
          </div>
        </div>
      </header>

      <main id="main" tabIndex={-1}>
        <section className="ln-hero">
          <div className="ln-wrap ln-hero-grid">
            <div>
              <h1>
                <span>Release control</span> for every pull request
              </h1>
              <p className="ln-lede">Stackspan plans the checks, runs them in GitHub Actions and holds the release until they pass</p>
              <div className="ln-actions">
                <Link className="ln-button ln-button-accent" href={routes.demo}>
                  Try the demo
                </Link>
                <Link className="ln-button ln-button-dark" href={routes.overview}>
                  Open the dashboard
                </Link>
              </div>
            </div>
            <div className="ln-hero-scene" data-ss-fill>
              <ClientStage ratio={DEMO}>
                <ReplanDemo />
              </ClientStage>
            </div>
          </div>
        </section>

        <section className="ln-deep ln-stack" aria-label="Runs on">
          <div className="ln-wrap ln-stack-inner">
            <p>Runs on AWS + GitHub</p>
            <ul>
              {STACK.map((name) => (
                <li key={name}>{name}</li>
              ))}
            </ul>
          </div>
        </section>

        <section className="ln-deep ln-product" id="product" aria-labelledby="product-title">
          <div className="ln-wrap">
            <div className="ln-centered">
              <p className="ln-eyebrow">The Stackspan release gate</p>
              <h2 id="product-title">Plan, check and approve releases from one place</h2>
            </div>
            <Tabs
              className="ln-feature-tabs"
              label="Product"
              items={FEATURES.map((feature) => ({
                id: feature.id,
                label: feature.tab,
                panel: (
                  <div className="ln-feature">
                    <div className="ln-feature-copy">
                      <h3>{feature.title}</h3>
                      <p>{feature.body}</p>
                      <Link className="ln-button ln-button-accent" href={feature.href}>
                        {feature.cta}
                      </Link>
                    </div>
                    <div className="ln-feature-scene" data-ss-fill>
                      <ClientStage ratio={feature.ratio}>{feature.scene}</ClientStage>
                    </div>
                  </div>
                ),
              }))}
            />
            <h3 className="ln-eyebrow ln-checks-title">Required by the starter policy</h3>
            <ul className="ln-checks">
              {CHECKS.map(({ name, body, Icon }) => (
                <li key={name}>
                  <span className="ln-check-icon">
                    <Icon size={28} strokeWidth={1.75} aria-hidden="true" />
                  </span>
                  <div>
                    <h4>{name}</h4>
                    <p>{body}</p>
                  </div>
                </li>
              ))}
            </ul>
          </div>
        </section>

        <section className="ln-band" id="scenarios" aria-labelledby="scenarios-title">
          <div className="ln-wrap">
            <div className="ln-centered">
              <p className="ln-eyebrow">Live demo</p>
              <h2 id="scenarios-title">Three pull requests, three outcomes</h2>
            </div>
            <Tabs
              className="ln-story-tabs"
              label="Demo scenarios"
              items={demoScenarios.map((scenario) => {
                const outcome = OUTCOMES[scenario.id];
                return {
                  id: scenario.id,
                  label: scenario.title,
                  panel: (
                    <div className="ln-story">
                      <div className="ln-story-copy">
                        <p className="ln-stat">
                          <span>{outcome.stat}</span> {outcome.label}
                        </p>
                        <h3>{outcome.title}</h3>
                        <p>{scenario.change}</p>
                        <Link className="ln-arrow-link" href={routes.demo}>
                          Run this scenario <Arrow />
                        </Link>
                      </div>
                      <div className="ln-story-checks">
                        <h4>Required checks</h4>
                        <ul>
                          {outcome.checks.map((check) => (
                            <li key={check.name} data-tone={check.tone}>
                              <span>{check.name}</span>
                              <span>{check.note}</span>
                            </li>
                          ))}
                        </ul>
                      </div>
                    </div>
                  ),
                };
              })}
            />
            <p className="ln-band-link">
              <a className="ln-arrow-link" href={DEMO_REPOSITORY}>
                See the demo repository <Arrow />
              </a>
            </p>
          </div>
        </section>

        <section className="ln-deep ln-limits" aria-labelledby="limits-title">
          <div className="ln-wrap ln-limits-grid">
            <div>
              <p className="ln-eyebrow">Limits and boundaries</p>
              <h2 id="limits-title">Capped by default, whatever the policy says</h2>
              <dl className="ln-limit-rows">
                {LIMITS.map((limit) => (
                  <div key={limit.label}>
                    <dt>{limit.label}</dt>
                    <dd>{limit.value}</dd>
                  </div>
                ))}
              </dl>
            </div>
            {BOUNDARIES.map((item) => (
              <article className="ln-boundary" key={item.name}>
                <p className="ln-boundary-name">{item.name}</p>
                <figure>
                  <figcaption>{item.file}</figcaption>
                  <pre>
                    <code>{item.code}</code>
                  </pre>
                </figure>
                <h3>{item.title}</h3>
                <Link className="ln-arrow-link" href={item.href}>
                  {item.link} <Arrow />
                </Link>
              </article>
            ))}
          </div>
        </section>

        <section className="ln-how" id="how" aria-labelledby="how-title">
          <div className="ln-wrap">
            <h2 id="how-title">How a run works</h2>
            <ol className="ln-steps">
              {STEPS.map((step, index) => (
                <li key={step.label}>
                  <span className="ln-step-number" aria-hidden="true">
                    {index + 1}
                  </span>
                  <p className="ln-step-label">{step.label}</p>
                  <h3>{step.title}</h3>
                </li>
              ))}
            </ol>
          </div>
        </section>

        <section className="ln-deep ln-start" id="questions" aria-labelledby="faq-title">
          <div className="ln-wrap ln-start-grid">
            <div className="ln-cta">
              <h2>Run a release in the demo</h2>
              <div className="ln-actions">
                <Link className="ln-button ln-button-accent" href={routes.demo}>
                  Try the demo
                </Link>
                <Link className="ln-button ln-button-outline" href={routes.connectRepository}>
                  Connect a repository
                </Link>
              </div>
            </div>
            <Faq title="Get to know Stackspan" items={QUESTIONS} />
          </div>
        </section>
      </main>

      <footer className="ln-footer">
        <div className="ln-wrap">
          <div className="ln-footer-grid">
            <div className="ln-footer-about">
              <span className="ln-brand">
                <Brand />
              </span>
              <p>Built for the AWS Amplify hackathon</p>
            </div>
            {FOOTER.map((column) => (
              <nav key={column.title} aria-label={column.title}>
                <h2>{column.title}</h2>
                <ul>
                  {column.links.map((link) => (
                    <li key={link.label}>
                      <Link href={link.href}>{link.label}</Link>
                    </li>
                  ))}
                </ul>
              </nav>
            ))}
          </div>
          <p className="ln-legal">Source-available under the PolyForm Noncommercial License 1.0.0</p>
        </div>
      </footer>
    </div>
  );
}
