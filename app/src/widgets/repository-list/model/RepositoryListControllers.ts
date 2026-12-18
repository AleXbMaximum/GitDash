import type { Place, Row } from "@/client/generated/host/commands";
import type { ClientView } from "@/entities/client/model/ClientView";
import type { RepositoryOperationController } from "@/entities/operation/model/RepositoryOperationController";
import type { RepositoryRequests } from "@/entities/operation/model/RepositoryRequests";
import type { DesktopCapabilities } from "@/shared/platform/DesktopCapabilities";

export interface RepositoryListEffects {
  revealInFiles(path: string): Promise<void>;
  openInEditor(path: string): Promise<void>;
  openInTerminal(path: string): Promise<void>;
  openWebAddress(address: string): Promise<void>;
  copyToClipboard(text: string): Promise<void>;
}

export interface RepositoryListControllers {
  client: ClientView;
  desktop: DesktopCapabilities;
  operations: RepositoryOperationController;
  effects: RepositoryListEffects;
}

/** One repository as the list draws it. */
export interface ListedRepository {
  row: Row;
  place: Place;
}

export interface RepositoryItemProps {
  item: ListedRepository;
  controllers: RepositoryListControllers;
  requests: RepositoryRequests;
}

/** Nothing runs that a press could collide with. */
export const isIdle = ({
  client,
  operations,
}: Pick<RepositoryListControllers, "client" | "operations">): boolean =>
  !client.catalog.scanning && !operations.operationBusy;
