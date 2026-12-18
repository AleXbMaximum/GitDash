import type { BusyKind, Receipt } from "@/client/generated/host/commands";
import type { RepositoryOperationController } from "@/entities/operation/model/RepositoryOperationController";
import type { ClientMirror } from "@/client/ClientMirror";

/** What runs, and what the last run left, as Rust's client tells it. For showing only. */
export class RepositoryOperationRuntime implements RepositoryOperationController {
  constructor(private readonly mirror: ClientMirror) {}

  get busy(): BusyKind | null {
    return this.mirror.operations.run;
  }

  get errorMessage(): string | null {
    return this.mirror.operations.error;
  }

  get localBusy(): boolean {
    return this.mirror.operations.transaction;
  }

  get operationBusy(): boolean {
    const { workflow, transaction, run } = this.mirror.operations;
    return workflow !== null || transaction || run !== null;
  }

  resultFor = (path: string): Receipt | undefined => this.mirror.resultFor(path);
}
