/**
 * What one repository's own controls ask for that opens a dialog first, wherever they are drawn.
 */
export interface RepositoryRequests {
  publishBranch(path: string): void;
  publishProject(path: string): void;
  trust(path: string): void;
  createBranch(path: string): void;
}
