import { pickExportTarget, pickFolder, pickListToRestore } from "@/client/host/desktop";
import type { DashboardEffects } from "@/pages/repository-dashboard/model/DashboardControllers";

export const dashboardEffects: DashboardEffects = {
  pickFolder,
  pickExportTarget,
  pickListToRestore,
};
