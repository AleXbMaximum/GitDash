/**
 * @vitest-environment happy-dom
 */

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it } from "vitest";
import { CredentialSignInDialog } from "@/features/credentials/ui/CredentialSignInDialog";
import type { SignInView } from "@/client/generated/host/commands";
import { drawnClient } from "@/test-support/clientFixture";

(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT =
  true;

const PASTE: SignInView = {
  title: "Sign in to ghe.example.com/team",
  dismissOnBackdrop: true,
  done: null,
  lede: "GitDash keeps this credential in its own store.",
  waiting: null,
  browser: null,
  registration: null,
  token: {
    label: "Paste an access token",
    create: null,
    placeholder: "token",
    note: [{ text: "It needs the repo scope.", mark: "plain" }],
    verifying: false,
    save: "Save token",
  },
  error: null,
};

let root: Root | null = null;

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  document.body.replaceChildren();
});

function draw(view: SignInView) {
  const client = drawnClient({ signIn: view });
  const host = document.body.appendChild(document.createElement("div"));
  root = createRoot(host);
  act(() => root?.render(<CredentialSignInDialog client={client} />));
  return { client, host };
}

describe("the sign-in dialog", () => {
  it("closes on Escape like every other dialog", () => {
    const { client } = draw(PASTE);
    act(
      () =>
        void document.activeElement!.dispatchEvent(
          new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }),
        ),
    );
    expect(client.sent).toEqual([{ kind: "closeSignIn" }]);
  });

  it("sends a pasted token once and keeps none of it", () => {
    const { client, host } = draw(PASTE);
    const field = host.querySelector<HTMLInputElement>('input[type="password"]')!;
    const write = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
    act(() => {
      write.call(field, "example-token");
      field.dispatchEvent(new Event("input", { bubbles: true }));
    });
    const save = [...host.querySelectorAll("button")].find((b) => b.textContent === "Save token")!;
    act(() => save.click());
    act(() => save.click());
    expect(client.sent).toEqual([{ kind: "saveToken", token: "example-token" }]);
    expect(field.value).toBe("");
  });
});
