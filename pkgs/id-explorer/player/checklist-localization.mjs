// Browser-side reader for the packaged Checklist Fluent subset. The host reads
// the release's source catalogue files; the Roc guest and its event log remain
// language-neutral.
const parseResource = (source) => {
  const messages = new Map();
  let current = null;
  for (const line of source.split(/\r?\n/)) {
    const entry = /^([a-z][a-z0-9-]*)\s*=\s*(.*)$/.exec(line);
    if (entry) {
      current = { value: entry[2], variants: new Map(), defaultVariant: null };
      messages.set(entry[1], current);
      continue;
    }
    if (!current) continue;
    const variant = /^\s+\*?\[([^\]]+)\]\s*(.*)$/.exec(line);
    if (variant) {
      current.variants.set(variant[1], variant[2]);
      if (line.trimStart().startsWith("*")) current.defaultVariant = variant[1];
    }
  }
  return messages;
};

const interpolate = (pattern, args) => pattern.replace(/\{\s*\$([a-z][a-z0-9_-]*)\s*\}/gi,
  (_match, key) => String(args[key] ?? ""));

const formatEntry = (entry, locale, args) => {
  if (!entry) return null;
  if (entry.variants.size) {
    const count = Number(args.count);
    if (!Number.isFinite(count)) throw new Error("Checklist plural message needs a numeric count");
    const category = new Intl.PluralRules(locale).select(count);
    const pattern = entry.variants.get(category) ?? entry.variants.get(entry.defaultVariant);
    if (pattern === undefined) throw new Error("Checklist plural message has no default variant");
    return interpolate(pattern, args);
  }
  return interpolate(entry.value, args);
};

export function createChecklistLocalization({ metadata, baseSource, overlaySource, appVersion }) {
  if (metadata?.app_id !== "checklist" || metadata.app_release !== appVersion) {
    throw new Error("Checklist locale catalogue does not match the selected app release");
  }
  if (metadata.format_version !== "fluent/1" || metadata.base_locale !== "en-US") {
    throw new Error("Unsupported Checklist locale catalogue format");
  }
  const overlayMeta = metadata.example_overlay;
  if (!overlayMeta || overlayMeta.locale !== "ar" ||
      !Array.isArray(metadata.translatable_ids) || !Array.isArray(metadata.protected_ids)) {
    throw new Error("Checklist locale catalogue has invalid overlay metadata");
  }
  const base = parseResource(baseSource);
  const overlay = parseResource(overlaySource);
  for (const id of metadata.translatable_ids) {
    if (!base.has(id)) throw new Error(`Checklist base catalogue is missing ${id}`);
  }
  for (const id of metadata.protected_ids) {
    if (!base.has(id) || overlay.has(id)) throw new Error(`Checklist overlay changes protected message ${id}`);
  }

  return Object.freeze({
    metadata,
    locales: Object.freeze([
      Object.freeze({ id: metadata.base_locale, label: "English" }),
      Object.freeze({ id: overlayMeta.locale, label: "العربية" }),
    ]),
    resolve(locale, id, args = {}) {
      const isTranslatable = metadata.translatable_ids.includes(id) && !metadata.protected_ids.includes(id);
      const supported = locale === metadata.base_locale || locale === overlayMeta.locale;
      const translated = isTranslatable && locale === overlayMeta.locale ? overlay.get(id) : null;
      const entry = translated ?? base.get(id);
      if (!entry) throw new Error(`Unknown Checklist message ${id}`);
      const resolvedLocale = translated ? overlayMeta.locale : metadata.base_locale;
      const status = translated ? "community_overlay"
        : !supported ? "unsupported_locale_fallback"
          : locale === overlayMeta.locale && isTranslatable ? "missing_message_fallback"
            : "packaged";
      return Object.freeze({
        text: formatEntry(entry, resolvedLocale, args),
        requestedLocale: locale,
        resolvedLocale,
        status,
        source: translated ? "demo overlay" : "packaged English",
        appId: metadata.app_id,
        appRelease: metadata.app_release,
        overlayId: translated ? overlayMeta.overlay_id : null,
        publisherId: translated ? overlayMeta.publisher_id : null,
      });
    },
  });
}

export async function loadChecklistLocalization({
  fetcher = globalThis.fetch,
  baseUrl = "./locales/checklist/",
  appVersion,
} = {}) {
  if (typeof fetcher !== "function") throw new Error("Checklist locale fetch is unavailable");
  const load = async (name) => {
    const response = await fetcher(new URL(name, new URL(baseUrl, import.meta.url)));
    if (!response.ok) throw new Error(`Could not load packaged Checklist locale asset ${name}`);
    return name.endsWith(".json") ? response.json() : response.text();
  };
  const [metadata, baseSource, overlaySource] = await Promise.all([
    load("catalogue.json"), load("en-US.ftl"), load("ar.example.ftl"),
  ]);
  return createChecklistLocalization({ metadata, baseSource, overlaySource, appVersion });
}
