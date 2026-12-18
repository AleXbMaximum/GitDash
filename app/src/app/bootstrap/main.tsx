import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

// Styles stay with their real owners, while the application composition root fixes their
// cascade in one auditable order. The flat iOS 27-inspired portable contract follows safe
// foundations; the Windows delta comes last and may only supply real host compatibility.
import "@/app/styles/foundation.css";
import "@/app/styles/ios27-portable.css";
import "@/app/styles/controls.css";
import "@/shared/ui/feedback/feedback.css";
import "@/shared/ui/hover-card/hover-card.css";
import "@/shared/ui/input/composer.css";
import "@/entities/operation/ui/result-label.css";
import "@/entities/change/ui/change-tree.css";
import "@/entities/change/ui/diff.css";
import "@/pages/repository-dashboard/repository-dashboard.css";
import "@/widgets/repository-list/repository-list.css";
import "@/shared/ui/menu/menu.css";
import "@/shared/ui/dialog/dialog.css";
import "@/features/repository-trust/ui/repository-trust.css";
import "@/features/credentials/ui/credentials.css";
import "@/shared/ui/pane/pane.css";
import "@/widgets/repository-detail/repository-detail.css";
import "@/features/agent-chat/ui/agent-chat.css";
import "@xterm/xterm/css/xterm.css";
import "@/features/terminal/ui/terminal.css";
import "@/features/working-tree/ui/working-tree.css";
import "@/features/file-editor/ui/file-editor.css";
import "@/features/history/ui/history.css";
import "@/features/stashes/ui/stashes.css";
import "@/features/git-log/ui/git-log.css";
import "@/features/remote-sync/ui/remote-sync.css";
import "@/features/repository-publishing/ui/repository-publishing.css";
import "@/features/worktrees/ui/worktrees.css";
import "@/widgets/repository-detail/dock.css";
import "@/app/styles/platform-windows.css";
import { ApplicationRoot } from "@/app/bootstrap/ApplicationRoot";
import { desktopEnvironment } from "@/client/host/presentation";
import {
  IOS27_VISUAL_LANGUAGE,
  configurePresentationPlatform,
  type RuntimePlatform,
} from "@/shared/platform/PresentationPlatform";

const root = document.getElementById("root");
if (!root) throw new Error("no #root in index.html");

async function bootstrap(container: HTMLElement): Promise<void> {
  let runtimePlatform: RuntimePlatform = "other";
  try {
    // `DesktopPlatform` is shared with GitDash Native and still names macOS and Linux; this
    // interface ships only on Windows, so any other answer is `other`.
    if ((await desktopEnvironment()).platform === "windows") runtimePlatform = "windows";
  } catch (error) {
    // The shared portable presentation is complete on its own. If the native bridge is not
    // available, keep OS-specific behavior disabled instead of guessing from browser text.
    console.error("Could not read the native desktop environment", error);
  }

  configurePresentationPlatform(runtimePlatform);

  const documentRoot = document.documentElement;
  documentRoot.dataset.platform = runtimePlatform;
  documentRoot.dataset.visualLanguage = IOS27_VISUAL_LANGUAGE;
  documentRoot.dataset.nativeShell = runtimePlatform;

  createRoot(container).render(
    <StrictMode>
      <ApplicationRoot />
    </StrictMode>,
  );
}

void bootstrap(root);
