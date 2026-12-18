import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import {
  message as showMessage,
  open as openDialog,
  save as saveDialog,
} from "@tauri-apps/plugin-dialog";
import {
  isPermissionGranted,
  requestPermission,
  sendNotification,
} from "@tauri-apps/plugin-notification";
import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import { commands } from "@/client/generated/host/commands";
import { ok } from "@/client/host/commandResult";

export const hasEditor = () => commands.hasEditor();
export const hasTerminal = () => commands.hasTerminal();
export const openInEditor = (path: string) => ok(commands.openInEditor(path));
export const openInTerminal = (path: string) => ok(commands.openInTerminal(path));
export const revealInFiles = (path: string) => revealItemInDir(path);
export const copyToClipboard = (text: string) => writeText(text);

/** A message that belongs to no screen, so nothing open in the window can hide it. */
export async function showNotice(text: string): Promise<void> {
  await showMessage(text, { title: "GitDash", kind: "warning" });
}

export const openWebAddress = (address: string): Promise<void> => openUrl(address);

export async function pickFolder(current: string): Promise<string | null> {
  const picked = await openDialog({
    directory: true,
    multiple: false,
    defaultPath: current,
  });
  return typeof picked === "string" ? picked : null;
}

export async function pickListToRestore(): Promise<string | null> {
  const picked = await openDialog({
    multiple: false,
    title: "Pick a list exported by GitDash",
    filters: [{ name: "GitDash list", extensions: ["tsv", "txt"] }],
  });
  return typeof picked === "string" ? picked : null;
}

/** No extension filter because Unix binaries have none and npm may install a Windows shim. */
export async function pickAgentExe(label: string): Promise<string | null> {
  const picked = await openDialog({
    multiple: false,
    directory: false,
    title: `Pick the ${label} executable`,
  });
  return typeof picked === "string" ? picked : null;
}

export async function pickExportTarget(): Promise<string | null> {
  return saveDialog({
    defaultPath: "gitdash-repos.tsv",
    title: "One line per repository: path, remote URL, branch",
    filters: [{ name: "GitDash list", extensions: ["tsv"] }],
  });
}

/** Where a `git archive` lands. The extension picks the format — git reads it from -o. */
export async function pickArchiveTarget(defaultName: string): Promise<string | null> {
  return saveDialog({
    defaultPath: defaultName,
    title: "Archive the tracked files at this commit",
    filters: [{ name: "Archive", extensions: ["zip", "tar", "tar.gz"] }],
  });
}

let notificationPermission: boolean | null = null;

/** Notification permission is requested only when the feature first has news to show. */
async function notificationsAuthorized(): Promise<boolean> {
  if (notificationPermission !== null) return notificationPermission;
  notificationPermission =
    (await isPermissionGranted()) || (await requestPermission()) === "granted";
  return notificationPermission;
}

export async function notify(title: string, body: string): Promise<void> {
  if (!(await notificationsAuthorized())) return;
  sendNotification({ title, body });
}

export const setBadge = (count: number) => ok(commands.setBadge(count));
