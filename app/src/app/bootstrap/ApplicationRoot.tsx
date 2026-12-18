import { useEffect, useSyncExternalStore } from "react";
import { applicationStore } from "@/app/composition/ApplicationStore";
import { dashboardEffects } from "@/app/composition/DashboardEffects";
import { desktopEffects } from "@/app/composition/DesktopEffects";
import type { DashboardControllers } from "@/pages/repository-dashboard/model/DashboardControllers";
import { RepositoryDashboardPage } from "@/pages/repository-dashboard/RepositoryDashboardPage";

const { client } = applicationStore;

const repositoryDetail = {
  client,
  desktop: applicationStore.desktopCapabilities,
  operations: applicationStore.operationController,
  fileDraft: applicationStore.fileDraft,
  commitDraft: applicationStore.commitDraft,
  agent: applicationStore.agentDrafts,
  effects: desktopEffects,
};

const repositoryList = {
  client,
  desktop: applicationStore.desktopCapabilities,
  operations: applicationStore.operationController,
  effects: desktopEffects,
};

export const dashboardControllers: DashboardControllers = {
  client,
  operations: applicationStore.operationController,
  repositoryList,
  repositoryDetail,
  effects: dashboardEffects,
};

/** App-owned subscription and composition boundary. Pages receive immutable controller wiring. */
export function ApplicationRoot() {
  useSyncExternalStore(
    applicationStore.subscribe,
    applicationStore.getSnapshot,
    applicationStore.getSnapshot,
  );

  useEffect(() => {
    void applicationStore.start();
  }, []);

  // Until Rust has said what there is, every view is missing rather than empty.
  if (!client.isComplete) return null;
  return <RepositoryDashboardPage controllers={dashboardControllers} />;
}
