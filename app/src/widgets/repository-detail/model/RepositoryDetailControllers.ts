import type { ClientView } from "@/entities/client/model/ClientView";
import type { RepositoryOperationController } from "@/entities/operation/model/RepositoryOperationController";
import type { AgentDrafts } from "@/features/agent-chat/model/AgentDrafts";
import type { FileDraft } from "@/features/file-editor/model/FileDraft";
import type { CommitDraft } from "@/features/working-tree/model/CommitDraft";
import type { DesktopCapabilities } from "@/shared/platform/DesktopCapabilities";

export interface RepositoryDetailEffects {
  openInEditor(path: string): Promise<void>;
  openInTerminal(path: string): Promise<void>;
  openWebAddress(address: string): Promise<void>;
  revealInFiles(path: string): Promise<void>;
}

export interface RepositoryDetailControllers {
  client: ClientView;
  fileDraft: FileDraft;
  commitDraft: CommitDraft;
  agent: AgentDrafts;
  desktop: DesktopCapabilities;
  operations: RepositoryOperationController;
  effects: RepositoryDetailEffects;
}
