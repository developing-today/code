// Google Drive v3 client for drive-door: the three reads the patch
// exchange needs — list a folder's children, read one file's
// metadata, and stream one file's bytes (alt=media). Everything is
// a plain GET against drive.googleapis.com with the service
// account's bearer token; downloads are streamed through, never
// buffered whole in the isolate (patch files are small, but the
// door's contract is a stream, not a copy).
//
// Upstream failures surface as DriveApiError carrying the HTTP
// status and a bounded snippet of Google's error body; the router
// maps them to 502 so a Drive-side problem never looks like an
// auth denial at this door.

const DRIVE_API = "https://www.googleapis.com/drive/v3";
const FILE_FIELDS = "id,name,mimeType,trashed,size,modifiedTime,md5Checksum,parents";
const PAGE_SIZE = 1000;

export interface DriveFile {
  id: string;
  name: string;
  mimeType: string;
  trashed: boolean;
  size: string | null;
  modifiedTime: string | null;
  md5Checksum: string | null;
  parents: string[] | null;
}

export class DriveApiError extends Error {
  readonly status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

function toDriveFile(raw: Record<string, unknown>): DriveFile {
  return {
    id: String(raw.id ?? ""),
    name: String(raw.name ?? ""),
    mimeType: String(raw.mimeType ?? ""),
    trashed: raw.trashed === true,
    size: typeof raw.size === "string" ? raw.size : null,
    modifiedTime: typeof raw.modifiedTime === "string" ? raw.modifiedTime : null,
    md5Checksum: typeof raw.md5Checksum === "string" ? raw.md5Checksum : null,
    parents: Array.isArray(raw.parents) ? raw.parents.filter((p): p is string => typeof p === "string") : null,
  };
}

async function driveJson(fetchFn: typeof fetch, token: string, url: string): Promise<Record<string, unknown>> {
  let res: Response;
  try {
    res = await fetchFn(url, { headers: { Authorization: `Bearer ${token}` } });
  } catch (e) {
    throw new DriveApiError(0, `Drive API unreachable: ${String((e as Error)?.message ?? e).slice(0, 160)}`);
  }
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new DriveApiError(res.status, `Drive API answered ${res.status}: ${text.slice(0, 200)}`);
  }
  return (await res.json()) as Record<string, unknown>;
}

/**
 * Every non-trashed child of a folder, following nextPageToken to
 * the end. Oracle: the result is the union of all pages — a folder
 * is never silently truncated at one page.
 */
export async function listChildren(fetchFn: typeof fetch, token: string, folderId: string): Promise<DriveFile[]> {
  const files: DriveFile[] = [];
  let pageToken: string | undefined;
  do {
    const params = new URLSearchParams({
      q: `'${folderId}' in parents and trashed = false`,
      fields: `nextPageToken,files(${FILE_FIELDS})`,
      pageSize: String(PAGE_SIZE),
      orderBy: "name",
    });
    if (pageToken) params.set("pageToken", pageToken);
    const page = await driveJson(fetchFn, token, `${DRIVE_API}/files?${params}`);
    const rawFiles = Array.isArray(page.files) ? page.files : [];
    for (const raw of rawFiles) {
      if (raw !== null && typeof raw === "object") files.push(toDriveFile(raw as Record<string, unknown>));
    }
    pageToken = typeof page.nextPageToken === "string" && page.nextPageToken !== "" ? page.nextPageToken : undefined;
  } while (pageToken);
  return files;
}

/** One file's metadata by id. */
export async function getFile(fetchFn: typeof fetch, token: string, fileId: string): Promise<DriveFile> {
  const params = new URLSearchParams({ fields: FILE_FIELDS });
  const raw = await driveJson(fetchFn, token, `${DRIVE_API}/files/${encodeURIComponent(fileId)}?${params}`);
  return toDriveFile(raw);
}

/**
 * One file's bytes as a streaming Response: the upstream body is
 * passed through untouched, with the upstream content type (or a
 * neutral default) and the file's name as a download disposition.
 */
export async function downloadFile(fetchFn: typeof fetch, token: string, fileId: string): Promise<Response> {
  const params = new URLSearchParams({ alt: "media" });
  let res: Response;
  try {
    res = await fetchFn(`${DRIVE_API}/files/${encodeURIComponent(fileId)}?${params}`, {
      headers: { Authorization: `Bearer ${token}` },
    });
  } catch (e) {
    throw new DriveApiError(0, `Drive API unreachable: ${String((e as Error)?.message ?? e).slice(0, 160)}`);
  }
  if (!res.ok || !res.body) {
    const text = res.body ? await res.text().catch(() => "") : "";
    throw new DriveApiError(res.status, `Drive download answered ${res.status}: ${text.slice(0, 200)}`);
  }
  return res;
}
