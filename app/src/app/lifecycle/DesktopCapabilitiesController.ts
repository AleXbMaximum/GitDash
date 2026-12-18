import * as desktop from "@/client/host/desktop";
import type { DesktopCapabilities } from "@/shared/platform/DesktopCapabilities";

/** Application-lifetime probes for optional desktop integrations. */
export class DesktopCapabilitiesController implements DesktopCapabilities {
  hasEditor = false;
  hasTerminal = false;

  constructor(private readonly changed: () => void) {}

  start(): void {
    void desktop.hasEditor().then((value) => {
      this.hasEditor = value;
      this.changed();
    });
    void desktop.hasTerminal().then((value) => {
      this.hasTerminal = value;
      this.changed();
    });
  }
}
