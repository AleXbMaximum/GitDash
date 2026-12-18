import type { ClientView } from "@/entities/client/model/ClientView";
import type { RepositoryOperationController } from "@/entities/operation/model/RepositoryOperationController";
import type { RepositoryDetailControllers } from "@/widgets/repository-detail/model/RepositoryDetailControllers";
import type { RepositoryListControllers } from "@/widgets/repository-list/model/RepositoryListControllers";

/** Platform effects requested by the page without importing host adapters into presentation. */
export interface DashboardEffects {
  pickFolder(current: string): Promise<string | null>;
  pickExportTarget(): Promise<string | null>;
  pickListToRestore(): Promise<string | null>;
}

/** Explicit page composition; each child receives only the controller branch it owns. */
export interface DashboardControllers {
  client: ClientView;
  operations: RepositoryOperationController;
  repositoryList: RepositoryListControllers;
  repositoryDetail: RepositoryDetailControllers;
  effects: DashboardEffects;
}
