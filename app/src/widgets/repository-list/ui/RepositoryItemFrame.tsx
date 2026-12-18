import type { HTMLAttributes, ReactNode } from "react";
import { ContextMenu } from "@/shared/ui/menu/Menu";
import type { RepositoryItemProps } from "@/widgets/repository-list/model/RepositoryListControllers";
import { RepositoryMenu } from "@/widgets/repository-list/ui/row/RepositoryMenu";

export type RepositoryKeyboardTarget = Omit<HTMLAttributes<HTMLDivElement>, "onClick"> & {
  "data-repository-path"?: string;
};

/**
 * The common focus and context-menu boundary for every repository presentation.
 *
 * List rows and cards are two layouts over the same repository. Keeping their menu here
 * prevents a layout from quietly losing a safety-sensitive entry (or gaining a shortcut that
 * bypasses the existing confirmation surface).
 */
export function RepositoryItemFrame({
  item,
  controllers,
  requests,
  className,
  keyboardTarget,
  children,
}: RepositoryItemProps & {
  className: string;
  keyboardTarget?: RepositoryKeyboardTarget;
  children: ReactNode;
}) {
  return (
    <ContextMenu
      className={className}
      targetProps={keyboardTarget}
      menu={<RepositoryMenu item={item} controllers={controllers} requests={requests} />}
    >
      {children}
    </ContextMenu>
  );
}
