import type { Metadata } from "next";
import { LiveRepositories } from "@/components/repository/live-repositories";

export const metadata: Metadata = { title: "Repositories" };

export default function RepositoriesPage() {
  return <LiveRepositories />;
}
