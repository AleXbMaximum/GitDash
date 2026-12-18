// One repository as the list hands it to its row or card, with features that do nothing.

import { vi } from "vitest";
import type { ChangeSummary, Place, Receipt, Row } from "@/client/generated/host/commands";
import type { RepositoryRequests } from "@/entities/operation/model/RepositoryRequests";
import { drawnClient, place, row, type DrawnClient } from "@/test-support/clientFixture";
import type {
  ListedRepository,
  RepositoryListControllers,
} from "@/widgets/repository-list/model/RepositoryListControllers";

export const listed = (
  shown: Row = row(),
  placed: Partial<Place> = {},
): ListedRepository => ({ row: shown, place: place(shown.path, placed) });

export const changeSummary = (overrides: Partial<ChangeSummary> = {}): ChangeSummary => ({
  categories: [{ category: "modified", text: "M1" }],
  filesHelp: "Files help",
  renamesIncomplete: false,
  added: "+1",
  removed: null,
  linesUnknown: false,
  linesHelp: "Lines help",
  card: { count: 1, groups: [], warning: null, note: null },
  ...overrides,
});

export function repositoryRequests() {
  return {
    publishBranch: vi.fn(),
    publishProject: vi.fn(),
    trust: vi.fn(),
    createBranch: vi.fn(),
  } satisfies RepositoryRequests;
}

export function listControllers({
  client = drawnClient(),
  result,
  busy = false,
}: {
  client?: DrawnClient;
  result?: Receipt;
  busy?: boolean;
} = {}): RepositoryListControllers {
  return {
    client,
    desktop: { hasEditor: false, hasTerminal: false },
    operations: { operationBusy: busy, resultFor: () => result },
    effects: {
      revealInFiles: vi.fn(),
      openInEditor: vi.fn(),
      openInTerminal: vi.fn(),
      openWebAddress: vi.fn(),
      copyToClipboard: vi.fn(),
    },
  } as unknown as RepositoryListControllers;
}
