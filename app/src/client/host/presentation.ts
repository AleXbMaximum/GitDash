import {
  commands,
  type DesktopEnvironment,
} from "@/client/generated/host/commands";

/** Read the desktop target from the native host; browser heuristics are not authoritative. */
export const desktopEnvironment = (): Promise<DesktopEnvironment> =>
  commands.desktopEnvironment();
