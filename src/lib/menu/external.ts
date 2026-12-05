/* Opens links in the default browser through the opener plugin. Only NatiDB's own GitHub pages are allowed. */
import { inDesktopShell } from "./ownership";

export const REPO_URL = "https://github.com/paulpwo/NatiDB";
export const ISSUE_URL = REPO_URL + "/issues/new";

export function isAllowedExternalUrl(url: string): boolean {
  return url === REPO_URL || url.startsWith(REPO_URL + "/");
}

/** Resolves true when the URL was handed to the browser; false when refused or it failed. */
export async function openExternal(url: string): Promise<boolean> {
  if (!isAllowedExternalUrl(url)) return false;
  try {
    if (inDesktopShell()) {
      const { openUrl } = await import("@tauri-apps/plugin-opener");
      await openUrl(url);
    } else {
      window.open(url, "_blank", "noopener,noreferrer");
    }
    return true;
  } catch {
    return false;
  }
}
