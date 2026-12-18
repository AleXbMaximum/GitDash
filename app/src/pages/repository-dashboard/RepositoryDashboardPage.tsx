// The main window.

import { useEffect, useRef, useState } from "react";
import {
  SHORTCUTS,
  WINDOW_COMMANDS,
  type WindowCommand,
} from "@/client/generated/host/commands";
import { CredentialSignInDialog } from "@/features/credentials/ui/CredentialSignInDialog";
import type { DashboardControllers } from "@/pages/repository-dashboard/model/DashboardControllers";
import { createDashboardRequests } from "@/pages/repository-dashboard/model/DashboardRequests";
import { DashboardDialogs } from "@/pages/repository-dashboard/ui/DashboardDialogs";
import { DashboardHeader } from "@/pages/repository-dashboard/ui/DashboardHeader";
import { isTextEditingTarget, matchesAccelShortcut } from "@/shared/lib/keyboard";
import { dispatchCommand, useCommandScope } from "@/shared/ui/command-scope/CommandScope";
import { DetailSheet } from "@/widgets/repository-detail/ui/DetailSheet";
import { RepositoryBatchToolbar } from "@/widgets/repository-list/ui/RepositoryBatchToolbar";
import { RepositoryFilterBar } from "@/widgets/repository-list/ui/RepositoryFilterBar";
import { RepositoryList } from "@/widgets/repository-list/ui/RepositoryList";
import { WorkspaceBar } from "@/widgets/repository-list/ui/WorkspaceBar";

export function dashboardCommandForKeyboardEvent(event: KeyboardEvent): WindowCommand | null {
  return SHORTCUTS.find(({ key, shift }) => matchesAccelShortcut(event, key, { shift }))?.id ?? null;
}

const FOCUSED_INPUT_COMMANDS: ReadonlySet<WindowCommand> = new Set([
  WINDOW_COMMANDS.selectAllVisible,
  WINDOW_COMMANDS.selectNoneVisible,
  WINDOW_COMMANDS.push,
  WINDOW_COMMANDS.pushAllVisible,
  WINDOW_COMMANDS.saveOrSync,
  WINDOW_COMMANDS.syncAllVisible,
  WINDOW_COMMANDS.pull,
  WINDOW_COMMANDS.pullAllVisible,
]);

export function RepositoryDashboardPage({ controllers }: { controllers: DashboardControllers }) {
  const { client, operations, repositoryList, repositoryDetail } = controllers;
  const [requests] = useState(() => createDashboardRequests(controllers));
  const search = useRef<HTMLInputElement>(null);
  const idle = !client.catalog.scanning && !operations.operationBusy;
  const surfaceClear = client.dialog === null && client.details === null;

  // Arrive ready when summoned by the global hotkey: whoever summoned it is almost always
  // about to look for a repository next
  useEffect(() => {
    const focus = () => {
      if (surfaceClear) search.current?.focus();
    };
    window.addEventListener("gitdash:summoned", focus);
    return () => window.removeEventListener("gitdash:summoned", focus);
  }, [surfaceClear]);

  const notTyping = () => !isTextEditingTarget(document.activeElement);
  const selecting = (id: WindowCommand, on: boolean) => ({
    id,
    enabled: () => surfaceClear && notTyping(),
    run: () => client.send({ kind: "selectVisible", on }),
  });
  const { batchGeneration, batchCommands } = client.listing;
  const batch = (id: WindowCommand) => ({
    id,
    enabled: () => idle && surfaceClear && notTyping() &&
      batchCommands.some((item) => item.command === id && item.available),
    run: () => client.send({ kind: "batch", command: id, generation: batchGeneration }),
  });

  useCommandScope([
    {
      id: WINDOW_COMMANDS.find,
      enabled: () => surfaceClear,
      run: () => {
        search.current?.focus();
        search.current?.select();
      },
    },
    {
      id: WINDOW_COMMANDS.rescan,
      enabled: () => idle && surfaceClear,
      run: () => client.send({ kind: "rescan" }),
    },
    selecting(WINDOW_COMMANDS.selectAllVisible, true),
    selecting(WINDOW_COMMANDS.selectNoneVisible, false),
    batch(WINDOW_COMMANDS.push),
    batch(WINDOW_COMMANDS.pushAllVisible),
    batch(WINDOW_COMMANDS.saveOrSync),
    batch(WINDOW_COMMANDS.syncAllVisible),
    batch(WINDOW_COMMANDS.pull),
    batch(WINDOW_COMMANDS.pullAllVisible),
  ]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const command = dashboardCommandForKeyboardEvent(event);
      if (!command) return;
      if (isTextEditingTarget(event.target) && FOCUSED_INPUT_COMMANDS.has(command)) return;
      const result = dispatchCommand(command);
      if (result !== "unhandled") event.preventDefault();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, []);

  return (
    <div className="app">
      <DashboardHeader controllers={controllers} requests={requests} idle={idle} search={search} />
      <WorkspaceBar client={client} />
      <RepositoryFilterBar client={client} idle={idle} />
      <RepositoryList
        controllers={repositoryList}
        requests={requests.repository}
        onAddFolder={() => void requests.addFolder()}
      />
      <RepositoryBatchToolbar client={client} idle={idle} />

      {client.details ? (
        <DetailSheet
          details={client.details}
          controllers={repositoryDetail}
          requests={requests.repository}
        />
      ) : null}

      <DashboardDialogs controllers={controllers} />

      {client.signIn ? <CredentialSignInDialog key={client.signIn.title} client={client} /> : null}
    </div>
  );
}
