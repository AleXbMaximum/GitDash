import { Fragment, useEffect, useRef } from "react";
import type { HistoryMenu as Drawn, MenuItem as Item } from "@/client/generated/host/commands";
import { copyToClipboard, pickArchiveTarget } from "@/client/host/desktop";
import type { ClientView } from "@/entities/client/model/ClientView";
import { MenuDivider, MenuItem, useFocusFirstItemOnArrival } from "@/shared/ui/menu/Menu";

export type HistoryDoors = Pick<ClientView, "send" | "inDetails">;

/// The menu of a commit, or of the ref `reference` names on it, as Rust wrote it. It is asked
/// for when it opens and drawn when it arrives; `drawn` is the menu Rust sent, whichever it is.
export function HistoryMenu({
  drawn,
  client,
  sha,
  reference,
}: {
  drawn: Drawn | null;
  client: HistoryDoors;
  sha: string;
  reference: string | null;
}) {
  // Rows are redrawn with every patch; only opening and closing the menu speak to Rust.
  const latest = useRef(client);
  latest.current = client;
  useEffect(() => {
    latest.current.inDetails({ kind: "openHistoryMenu", sha, reference });
    return () => latest.current.inDetails({ kind: "closeHistoryMenu", sha, reference });
  }, [sha, reference]);
  const ours = drawn !== null && drawn.sha === sha && drawn.reference === reference ? drawn : null;
  useFocusFirstItemOnArrival(ours !== null);
  if (ours === null) return null;
  return <Items client={client} menu={ours} />;
}

function Items({ client, menu }: { client: HistoryDoors; menu: Drawn }) {
  const carryOut = (item: Item, index: number) => {
    const { effect } = item;
    switch (effect.kind) {
      case "choose":
        client.inDetails({ kind: "chooseHistoryMenuItem", index });
        return;
      case "copy":
        void copyToClipboard(effect.text);
        return;
      case "archive":
        // The pick-a-path step is the confirmation: nothing in the repository changes.
        // Details may have moved on by the time it is picked, so the repository is named.
        void pickArchiveTarget(effect.suggested).then((out) => {
          if (!out) return;
          client.send({ kind: "archive", path: effect.path, reference: effect.reference, out });
        });
    }
  };
  return (
    <>
      {menu.items.map((item, index) => (
        <Fragment key={index}>
          {item.divider ? <MenuDivider /> : null}
          <MenuItem
            disabled={!item.enabled}
            danger={item.danger}
            title={item.title ?? undefined}
            onClick={() => carryOut(item, index)}
          >
            {item.label}
          </MenuItem>
        </Fragment>
      ))}
    </>
  );
}
