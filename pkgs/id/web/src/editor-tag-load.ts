/** A tag load may update only the panel and document it started for. */
type TagPanel = { dataset: { filename?: string } };

export function createEditorTagLoadGuard(currentPanel: () => TagPanel | null) {
  let revision = 0;

  return (filename: string): (() => boolean) | null => {
    const panel = currentPanel();
    const encoded = panel?.dataset.filename;
    if (!panel || !encoded) return null;
    try {
      if (decodeURIComponent(encoded) !== filename) return null;
    } catch {
      return null;
    }

    const request = ++revision;
    return () =>
      request === revision && currentPanel() === panel && panel.dataset.filename === encoded;
  };
}
