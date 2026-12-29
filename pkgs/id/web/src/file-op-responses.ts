/** Runtime shape validation for the editor shell's file-operation API responses. */

/**
 * The four file-operation handlers in `main.ts` (POST /api/save,
 * /api/new, /api/rename, /api/copy) used to cast their `fetch` JSON
 * responses with bare `as` casts and use the fields unchecked (#7837).
 * A 200 response with the wrong shape (proxy error page parsed as
 * JSON, a partial deploy, a server-side change) was therefore treated
 * as success: save reported `{ ok: true }` and set
 * `editorContainer.dataset.hash` to the literal string "undefined"
 * (corrupting every later save in the session), and new/rename/copy
 * navigated to `/edit/undefined` after announcing success.
 *
 * These guards are the runtime check the casts replaced. Each handler
 * validates the parsed body before any field is used; on a wrong
 * shape no state is mutated and the failure is reported through the
 * same channel as a non-OK response.
 */

export interface SaveFileResponse {
  hash: string;
  name: string;
  archive_name: string | null;
}

export interface NewFileResponse {
  hash: string;
  name: string;
}

export interface RenameFileResponse {
  name: string;
  hash: string;
  archived_original: string | null;
  archived_replaced: string | null;
}

export interface CopyFileResponse {
  name: string;
  hash: string;
}

export interface SendFileResponse {
  name: string;
  dest_name: string;
  dest: string;
  hash: string;
  already_present: boolean;
  replaced: boolean;
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

const isNonEmptyString = (value: unknown): value is string => typeof value === "string" && value.length > 0;

const isStringOrNull = (value: unknown): value is string | null => typeof value === "string" || value === null;

export function isSaveFileResponse(value: unknown): value is SaveFileResponse {
  return (
    isRecord(value) &&
    isNonEmptyString(value.hash) &&
    isNonEmptyString(value.name) &&
    isStringOrNull(value.archive_name)
  );
}

export function isNewFileResponse(value: unknown): value is NewFileResponse {
  return isRecord(value) && isNonEmptyString(value.hash) && isNonEmptyString(value.name);
}

export function isRenameFileResponse(value: unknown): value is RenameFileResponse {
  return (
    isRecord(value) &&
    isNonEmptyString(value.name) &&
    isNonEmptyString(value.hash) &&
    isStringOrNull(value.archived_original) &&
    isStringOrNull(value.archived_replaced)
  );
}

export function isCopyFileResponse(value: unknown): value is CopyFileResponse {
  return isRecord(value) && isNonEmptyString(value.name) && isNonEmptyString(value.hash);
}

/**
 * Guard for POST /api/files/send responses (#5346). A send is reported
 * as done only from a well-shaped receipt: the handler answers 200
 * only after the destination confirmed blob completion and name
 * registration, and a wrong-shape 200 must never be counted as a
 * successful send (the #7837 failure mode, applied to sends).
 */
export function isSendFileResponse(value: unknown): value is SendFileResponse {
  return (
    isRecord(value) &&
    isNonEmptyString(value.name) &&
    isNonEmptyString(value.dest_name) &&
    isNonEmptyString(value.dest) &&
    isNonEmptyString(value.hash) &&
    typeof value.already_present === "boolean" &&
    typeof value.replaced === "boolean"
  );
}

export type FileOperation = "save" | "new" | "rename" | "copy" | "delete" | "restore" | "send";

export interface FileOpError {
  /** Stable machine-readable class, e.g. "restore-missing". */
  kind: string;
  /** The user-facing message for this response class. */
  message: string;
  /** Whether retrying the same request could plausibly succeed. */
  retryable: boolean;
}

/**
 * Map a file-operation HTTP failure to its UI message (#26223).
 *
 * The status classes and generic messages mirror the mapping the batch
 * UI already applies in `file-batch.ts`; this pins them in one tested
 * place and adds the operation-specific classes the generic map cannot
 * express. The pinned case is POST /api/restore (WEB.md: "404 if
 * missing, 409 if not deleted"; `restore_handler` in
 * crates/id-web/src/routes/file_handlers.rs answers exactly those):
 * a generic 404/409 message would tell the user the wrong thing in
 * both cases. `status: null` is a network failure (the fetch itself
 * rejected, so no response exists).
 */
export function mapFileOpError(status: number | null, operation: FileOperation = "save"): FileOpError {
  if (status === null) {
    return { kind: "network-failure", message: "Connection lost. Check before retrying.", retryable: true };
  }
  if (operation === "restore" && status === 404) {
    return {
      kind: "restore-missing",
      message: "File not found. It may have been permanently deleted.",
      retryable: false,
    };
  }
  if (operation === "restore" && status === 409) {
    return {
      kind: "restore-not-deleted",
      message: "File is not deleted, so there is nothing to restore.",
      retryable: false,
    };
  }
  switch (status) {
    case 400:
      return { kind: "bad-request", message: "Check the submitted details.", retryable: false };
    case 401:
    case 403:
      return { kind: "forbidden", message: "Permission denied.", retryable: false };
    case 404:
      return { kind: "missing", message: "File no longer available.", retryable: false };
    case 409:
      return {
        kind: "conflict",
        message: "A different file already uses this name at the destination.",
        retryable: false,
      };
    case 429:
      return { kind: "rate-limited", message: "Rate limited. Try again later.", retryable: true };
    case 503:
      return { kind: "unavailable", message: "Service unavailable.", retryable: true };
    default:
      return {
        kind: "unexpected",
        message: `Could not confirm the operation (HTTP ${status}).`,
        retryable: status >= 500,
      };
  }
}
