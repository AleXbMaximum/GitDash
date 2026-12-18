import type { MouseEvent } from "react";
import { CircleX, Eye, EyeOff, ListFilter, Pin } from "lucide-react";
import type { StatusFilter } from "@/client/generated/host/commands";
import type { ClientView } from "@/entities/client/model/ClientView";
import { Menu, MenuDivider, MenuItem } from "@/shared/ui/menu/Menu";

export function RepositoryFilterBar({ client, idle }: { client: ClientView; idle: boolean }) {
  const { filter } = client.listing;
  const selected = filter.moreStatuses.filter((choice) => choice.chosen);
  const moreTitle = selected.map((choice) => choice.title).join(", ") || "More status filters";
  const toggle = (status: StatusFilter, event: MouseEvent) =>
    client.send({ kind: "toggleStatus", status, additive: event.ctrlKey || event.metaKey });

  return (
    <div className="filterbar">
      <div className="filter-display">
        <div className="filter-expanded">
          <div className="segmented">
            {filter.views.map(({ id, title, chosen }) => (
              <button
                key={id}
                type="button"
                className={chosen ? "on" : ""}
                disabled={!idle}
                onClick={() => client.send({ kind: "setView", view: id })}
              >
                {title}
              </button>
            ))}
          </div>

          <Menu
            className="btn btn-small filter-sort"
            disabled={!idle}
            title={filter.sortTitle}
            trigger={<span className="filter-sort-label">{filter.sortTitle} ▾</span>}
          >
            {filter.sorts.map(({ id, title, chosen }) => (
              <MenuItem
                key={id}
                checked={chosen}
                onClick={() => client.send({ kind: "setSort", sort: id })}
              >
                {title}
              </MenuItem>
            ))}
          </Menu>

          <div className="segmented" role="group" aria-label="Repository layout">
            {filter.layouts.map(({ id, title, chosen }) => (
              <button
                key={id}
                type="button"
                aria-pressed={chosen}
                className={chosen ? "on" : ""}
                onClick={() => client.send({ kind: "setLayout", layout: id })}
              >
                {title}
              </button>
            ))}
          </div>

          {filter.hidden ? (
            <button
              type="button"
              className="link filter-hidden"
              title={filter.hidden.help}
              onClick={() => client.send({ kind: "showHidden", on: !filter.hidden?.showing })}
            >
              {filter.hidden.showing ? <Eye size={12} /> : <EyeOff size={12} />}
              <span className="filter-hidden-label">{filter.hidden.label}</span>
            </button>
          ) : null}
        </div>
        <div className="filter-compact">
          <Menu className="btn btn-small" title="Display options" trigger="View ▾">
            {filter.views.map(({ id, title, chosen }) => (
              <MenuItem key={id} checked={chosen} disabled={!idle}
                onClick={() => client.send({ kind: "setView", view: id })}>
                {title}
              </MenuItem>
            ))}
            <MenuDivider />
            {filter.sorts.map(({ id, title, chosen }) => (
              <MenuItem key={id} checked={chosen} disabled={!idle}
                onClick={() => client.send({ kind: "setSort", sort: id })}>
                {title}
              </MenuItem>
            ))}
            <MenuDivider />
            {filter.layouts.map(({ id, title, chosen }) => (
              <MenuItem key={id} checked={chosen}
                onClick={() => client.send({ kind: "setLayout", layout: id })}>
                {title}
              </MenuItem>
            ))}
            {filter.hidden && (
              <MenuItem checked={filter.hidden.showing} title={filter.hidden.help}
                onClick={() => client.send({ kind: "showHidden", on: !filter.hidden?.showing })}>
                {filter.hidden.label}
              </MenuItem>
            )}
          </Menu>
        </div>
      </div>

      <div className="filter-statuses" role="group" aria-label="Status filters">
        {filter.filtered && (
          <button
            type="button"
            className="icon-btn filter-clear"
            title="Clear status filters"
            aria-label="Clear status filters"
            onClick={() => client.send({ kind: "clearStatuses" })}
          >
            <CircleX size={14} />
          </button>
        )}
        <button
          type="button"
          className={`chip-filter filter-pinned${filter.keepPinned ? " on" : ""}`}
          title={filter.pinnedHelp}
          aria-label={`Keep pinned visible (${filter.pinnedCount})`}
          aria-pressed={filter.keepPinned}
          onClick={() => client.send({ kind: "keepPinned", on: !filter.keepPinned })}
        >
          <Pin size={12} aria-hidden="true" />
          <span className="chip-count">{filter.pinnedCount}</span>
        </button>
        {filter.statuses.map(({ id, chosen, title, help, count }) => (
          <button
            key={id}
            type="button"
            data-status-filter={id}
            title={help}
            aria-pressed={chosen}
            className={`chip-filter${chosen ? " on" : ""}`}
            onClick={(event) => toggle(id, event)}
          >
            <span className="chip-filter-label">{title}</span>
            <span className={`chip-count${count === 0 ? " zero" : ""}`}>{count}</span>
          </button>
        ))}
        <Menu
          className={`icon-btn filter-more${selected.length ? " icon-btn-on" : ""}`}
          title={moreTitle}
          align="end"
          trigger={<ListFilter size={14} />}
        >
          {filter.moreStatuses.map(({ id, title, help, count, chosen }) => (
            <MenuItem key={id} checked={chosen} title={help} onClick={(event) => toggle(id, event)}>
              {title} ({count})
            </MenuItem>
          ))}
        </Menu>
      </div>
    </div>
  );
}
