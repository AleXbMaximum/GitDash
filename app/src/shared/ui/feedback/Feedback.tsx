// Generic badges and empty states shared across presentation owners.

import type { ReactNode } from "react";

export type BadgeColor =
  | "blue"
  | "orange"
  | "teal"
  | "indigo"
  | "green"
  | "red"
  | "purple"
  | "gray";

export function Badge({
  text,
  color,
  title,
}: {
  text: string;
  color: BadgeColor;
  title?: string;
}) {
  return (
    <span className={`badge badge-${color}`} title={title}>
      {text}
    </span>
  );
}

export function Placeholder({
  icon,
  title,
  description,
  action,
  role,
}: {
  icon: ReactNode;
  title: string;
  description?: string;
  action?: ReactNode;
  /// "alert" for a failure that appears by itself; "status" for progress that changes by itself.
  role?: "alert" | "status";
}) {
  return (
    <div className="placeholder" role={role}>
      <div className="placeholder-icon">{icon}</div>
      <div className="placeholder-title">{title}</div>
      {description ? <div className="placeholder-desc">{description}</div> : null}
      {action}
    </div>
  );
}
