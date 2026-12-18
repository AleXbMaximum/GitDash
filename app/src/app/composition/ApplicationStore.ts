import { ClientFollower } from "@/app/lifecycle/ClientFollower";
import { DesktopCapabilitiesController } from "@/app/lifecycle/DesktopCapabilitiesController";
import { GlobalShortcut } from "@/app/lifecycle/GlobalShortcut";
import { RepositoryOperationRuntime } from "@/app/orchestration/repository-operations/RepositoryOperationRuntime";
import type { PlatformEffect } from "@/client/generated/host/commands";
import { AgentDrafts } from "@/features/agent-chat/model/AgentDrafts";
import { FileDraft } from "@/features/file-editor/model/FileDraft";
import { CommitDraft } from "@/features/working-tree/model/CommitDraft";
import { ClientMirror } from "@/client/ClientMirror";
import {
  notify,
  openWebAddress,
  revealInFiles,
  setBadge,
  showNotice,
} from "@/client/host/desktop";
import * as hostWindow from "@/client/host/window";

/**
 * Application composition root and the UI's single invalidation signal.
 *
 * What the window shows comes from Rust through `client`. The coordinators below are the
 * features that are still TypeScript; this class wires their narrow runtime ports and starts
 * platform lifecycle listeners.
 */
export class ApplicationStore {
  readonly client: ClientMirror;
  readonly operationController: RepositoryOperationRuntime;
  readonly fileDraft: FileDraft;
  readonly commitDraft: CommitDraft;
  readonly agentDrafts: AgentDrafts;
  readonly desktopCapabilities: DesktopCapabilitiesController;

  private readonly listeners = new Set<() => void>();
  private version = 0;
  private started = false;

  constructor() {
    const changed = () => this.touch();

    this.client = new ClientMirror({
      patched: (changes) => {
        follower.patched(changes);
        this.touch();
      },
      effect: (effect) => this.carryOut(effect),
    });
    const { client } = this;
    const shortcut = new GlobalShortcut({
      toggled: (visible) => {
        client.send({ kind: "setWindowVisible", on: visible });
        if (visible) window.dispatchEvent(new Event("gitdash:summoned"));
      },
      report: (error) => client.send({ kind: "reportGlobalShortcut", error }),
    });

    this.operationController = new RepositoryOperationRuntime(client);
    this.desktopCapabilities = new DesktopCapabilitiesController(changed);

    this.agentDrafts = new AgentDrafts(changed);

    this.commitDraft = new CommitDraft(changed);

    this.fileDraft = new FileDraft(changed);


    const follower = new ClientFollower({
      badgeChanged: (count) => void setBadge(count),
      shortcutWanted: (on) => shortcut.follow(on),
    });
  }

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  getSnapshot = (): number => this.version;

  async start(): Promise<void> {
    if (this.started) return;
    this.started = true;

    await this.client.attach();
    this.desktopCapabilities.start();

    void hostWindow.onFileDrop((path) => {
      this.client.send({ kind: "addFolder", path });
    });
  }

  private touch(): void {
    this.version += 1;
    for (const listener of this.listeners) listener();
  }

  private carryOut(effect: PlatformEffect): void {
    switch (effect.kind) {
      case "notice":
        void showNotice(effect.message);
        return;
      case "reveal":
        void revealInFiles(effect.path);
        return;
      case "announce":
        void notify(effect.title, effect.body);
        return;
      case "openUrl":
        void openWebAddress(effect.url);
    }
  }
}

export const applicationStore = new ApplicationStore();
