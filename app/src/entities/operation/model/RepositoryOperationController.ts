import type { BusyKind, Receipt } from "@/client/generated/host/commands";

/** Shared application-operation state presented to pages and widgets. */
export interface RepositoryOperationController {
  readonly busy: BusyKind | null;
  readonly localBusy: boolean;
  readonly operationBusy: boolean;

  resultFor(path: string): Receipt | undefined;
}
