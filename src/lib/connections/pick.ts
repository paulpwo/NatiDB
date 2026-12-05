/* Native file picker (Tauri dialog plugin). Resolves null when cancelled or unavailable. */

export async function pickFile(title: string): Promise<string | null> {
  try {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const chosen = await open({ title, multiple: false, directory: false });
    return typeof chosen === "string" ? chosen : null;
  } catch {
    return null;
  }
}
