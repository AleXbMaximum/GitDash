// The features behind an open repository, each doing nothing until a test says otherwise.

import { vi } from "vitest";
import { drawnClient, type DrawnClient } from "@/test-support/clientFixture";
import type { RepositoryDetailControllers } from "@/widgets/repository-detail/model/RepositoryDetailControllers";

export function detailControllers(client: DrawnClient = drawnClient()) {
  const operations = { operationBusy: false, resultFor: vi.fn(() => undefined) };
  const controllers = {
    client,
    fileDraft: {},
    operations,
    commitDraft: { read: () => "", set: vi.fn() },
    history: {},
    worktrees: {},
    agent: {},
    terminal: { terminalMountVersion: 0 },
    desktop: { hasEditor: false, hasTerminal: false },
    effects: {
      openInEditor: vi.fn(),
      openInTerminal: vi.fn(),
      openWebAddress: vi.fn(),
      revealInFiles: vi.fn(),
    },
  } as unknown as RepositoryDetailControllers;
  return { client, controllers, operations };
}
