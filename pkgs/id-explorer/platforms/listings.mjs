import { profiles } from "./profiles.mjs";

// Keep existing asset URLs stable for cached downloads and off-line clients.
const base = "/try/platforms/";
export const runtimePreviewPath = "/try/runtimes/v1/";
export const platforms = profiles.map(p => {
  const asset = new URL(p.download || p.file, "https://id.invalid"+base).pathname;
  const commands = p.command ? [{
    title:"Native launch",
    markdown:"Run from the repository root with the compiled binary and guest present. Adjust the executable path for a custom target directory.\n\n`"+p.command+"`",
  }] : [];
  if (p.type === "world" || p.type === "protocol") {
    commands.push({
      title:"Run the downloaded world",
      markdown:[
        "Use a local ID build with world support. From the download directory with ID_WORLD_ADMIN_TOKEN set in the environment, run",
        "`id serve --world --world-module "+p.file+"`",
        "The server runs the Plaza module. Each shell supplies its own presentation and transport.",
        "To join from a compiled shell, set NODE_ID and CAPABILITY to your world connection details.",
        "`id-tui-shell --node \"$NODE_ID\" --capability \"$CAPABILITY\"`",
        "`id-native-shell --node \"$NODE_ID\" --capability \"$CAPABILITY\"`",
      ].join("\n"),
    });
  }
  const kind = p.kind || "platform";
  const isRocPlatform = kind === "platform" && p.rocAppPlatform === true;
  const secondaryGenre = {
    flock: "simulation",
    trail: "arcade",
    chip: "programming",
    study: "programming",
    stdio: "dev-tool",
    world: "dev-tool",
    protocol: "dev-tool",
  }[p.type] ?? "dev-tool";
  const primaryGenre = isRocPlatform
    ? "platform"
    : kind === "cartridge-machine"
      ? (p.type === "chip" ? "programming" : "arcade")
      : secondaryGenre;
  const genres = isRocPlatform
    ? ["platform", secondaryGenre]
    : kind === "cartridge-machine"
      ? (p.type === "chip" ? ["programming", "simulation"] : ["arcade", "programming"])
      : [secondaryGenre];
  return {
    id:p.id, namespace:"id", name:p.id, title:p.title, kind, version:"Bundled",
    runtimeKind:p.runtimeKind || (isRocPlatform ? "id-roc-platform" : kind),
    ...(p.previewRole ? { previewRole:p.previewRole } : {}),
    rocAppPlatform:Boolean(isRocPlatform),
    upstreamName:p.upstreamName || p.title,
    compatibilityTier:p.compatibilityTier || (isRocPlatform ? "id-roc-catalog" : "fixture-preview"),
    compatibilityScope:p.compatibilityScope || "",
    ...(p.consoleRoute ? { consoleRoute:p.consoleRoute } : {}),
    ...(!isRocPlatform ? { machineTarget:p.target } : {}),
    primaryGenre, genres,
    cabinetIcon:`/try/store/cabinet-icons/${p.id}.svg`,
    description:p.description,
    audience:isRocPlatform ? "App developers and testers" : kind === "cartridge-machine" ? "Cartridge players and VM explorers" : "App developers and testers",
    launch:p.launch ? base+p.launch : runtimePreviewPath+"?id="+p.id, asset, filename:asset.split("/").pop().replace(/\.download$/,""),
    featured:false, image:"", video:"", topology:"local", shards:1, capacity:1,
    platforms:isRocPlatform ? ["Web",p.target] : ["Web"],
    required:["WebAssembly",...(["flock","trail"].includes(p.type) ? ["Canvas"] : [])],
    optional:[], degraded:p.instructions,
    limitations:Array.isArray(p.limitations) ? p.limitations : [],
    pages:[{title:"Running this example",markdown:p.instructions+"\n\nSource in `pkgs/id/"+p.path+"`."},...commands],
  };
});
