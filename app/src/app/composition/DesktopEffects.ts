import {
  copyToClipboard,
  openInEditor,
  openInTerminal,
  openWebAddress,
  revealInFiles,
} from "@/client/host/desktop";
import type { RepositoryDetailEffects } from "@/widgets/repository-detail/model/RepositoryDetailControllers";
import type { RepositoryListEffects } from "@/widgets/repository-list/model/RepositoryListControllers";

export const desktopEffects: RepositoryDetailEffects & RepositoryListEffects = {
  openInEditor: async (path) => {
    await openInEditor(path);
  },
  openInTerminal: async (path) => {
    await openInTerminal(path);
  },
  openWebAddress,
  revealInFiles,
  copyToClipboard,
};
