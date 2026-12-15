import type { Metadata } from "next";
import { notFound } from "next/navigation";
import { ActivityCard, ApproveDemo, ClientStage, GateBlockedCard, PolicyCard, ReplanDemo } from "@/components/stage";

// A bare page per scene, outside the dashboard shell, for capturing stills and
// video and for checking a scene on its own. Not linked from the app.

const SCENES = {
  replan: { Scene: ReplanDemo, width: 720, height: 400 },
  approve: { Scene: ApproveDemo, width: 720, height: 400 },
  "gate-blocked": { Scene: GateBlockedCard, width: 560, height: 340 },
  policy: { Scene: PolicyCard, width: 560, height: 340 },
  activity: { Scene: ActivityCard, width: 560, height: 340 },
} as const;

type Name = keyof typeof SCENES;

export const metadata: Metadata = { title: "Scene", robots: { index: false, follow: false } };

export function generateStaticParams() {
  return Object.keys(SCENES).map((scene) => ({ scene }));
}

export default async function ScenePage({ params }: { params: Promise<{ scene: string }> }) {
  const { scene } = await params;
  if (!(scene in SCENES)) notFound();
  const { Scene, width, height } = SCENES[scene as Name];
  return (
    <main style={{ display: "grid", placeItems: "center", minHeight: "100dvh", padding: 16, background: "#fff" }}>
      <div id="example" style={{ width: "100%", maxWidth: width }}>
        <ClientStage ratio={width / height}>
          <Scene />
        </ClientStage>
      </div>
    </main>
  );
}
