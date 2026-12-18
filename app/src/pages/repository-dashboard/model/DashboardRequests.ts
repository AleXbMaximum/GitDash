// What a press on the dashboard or in Details leads to: an act, a dialog, or a plan that becomes
// one of them once it is made.

import type { RepositoryRequests } from "@/entities/operation/model/RepositoryRequests";
import type { DashboardControllers } from "@/pages/repository-dashboard/model/DashboardControllers";

export interface DashboardRequests {
  readonly repository: RepositoryRequests;
  addFolder(): Promise<void>;
  exportList(workspaceGeneration: number | null): Promise<void>;
  chooseRestoreList(): Promise<void>;
  publishProject(path?: string): void;
}

type Wiring = Pick<DashboardControllers, "client" | "effects">;

export function createDashboardRequests(controllers: Wiring): DashboardRequests {
  const { client, effects } = controllers;

  const publishProject = (path?: string) =>
    client.send({ kind: "openPublishProject", path: path ?? null });

  return {
    repository: {
      publishBranch: (path) => client.send({ kind: "askPublishBranch", path }),
      publishProject,
      trust: (path) => client.send({ kind: "askTrust", path }),
      createBranch: (path) => client.send({ kind: "askNewBranch", path }),
    },
    publishProject,

    async addFolder() {
      const path = await effects.pickFolder(client.catalog.folders[0] ?? "");
      if (path !== null) client.send({ kind: "addFolder", path });
    },

    async exportList(workspaceGeneration) {
      const target = await effects.pickExportTarget();
      if (!target) return;
      client.send({ kind: "exportList", target, workspaceGeneration });
    },

    async chooseRestoreList() {
      const source = await effects.pickListToRestore();
      if (!source) return;
      client.send({ kind: "previewRestore", source });
    },
  };
}
