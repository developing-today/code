import { readFile } from "node:fs/promises";
import { serveBootPack } from "../graph/boot.mjs";
import { builtInPublications } from "../src/builtin-publications.mjs";
import { releaseManifest } from "../src/named-release.mjs";
import { bootReader, prepareBootRelease } from "../src/release-boot.mjs";
import { scenario } from "./closure-fixture.mjs";
import { encode, file, key } from "./release-fixture.mjs";

export async function builtIn(t, owned) {
  const f = await scenario(t, owned?.bucket, "first-party", owned);
  const platform = file("examples/roc-web-wasm/platform.roc",
    new Uint8Array(await readFile("../id/examples/roc-web-wasm/platform.roc")), "text");
  const art = owned?.art ?? file("shared/icon.svg", encode('<svg xmlns="http://www.w3.org/2000/svg"><circle r="8"/></svg>'), "text");
  const later = owned?.late ? [owned.late] : [];
  const details = { platform: platform.id,
    shared: owned?.art ? [art, ...later].map(item => ({ object: item.id, kind: "art",
      author: "developing.today LLC & contributors", license: "Apache-2.0 OR MIT" })) :
      [{ object: art.id, kind: "art", author: "Fixture Artist", license: "CC0-1.0" }] };
  await f.add(f.source, ["source", "dependency"]);
  await f.add(platform, ["platform", "dependency"]);
  for (const item of [art, ...later]) await f.add(item, ["art", "dependency"]);
  f.rows.get(f.wasm.id).roles.push("dependency");
  f.rows.get(f.demo.id).roles.push("dependency");
  f.plan.purpose = "publish";
  f.plan.effects = [];
  const pair = await key();
  const signer = { role: "publisher", actor: "release", issued: Date.now(), key: pair.privateKey };
  const trust = { role: signer.role, actor: signer.actor, key: pair.publicKey };
  const authorize = () => "public";
  const read = hash => [...f.graph.values()].find(x => x.file.hash === hash)?.bytes;
  const pack = await prepareBootRelease({ ...f.payload, host: f.namesHost, builtIn: details,
    release: { ...f.status.packet, bytes: f.wasm.bytes, seed: BigInt(owned?.seed ?? 0) },
    signer, authorize, read,
    authorRefs: [art.id], resolve: id => f.graph.get(id)?.file });
  const wire = file("bundle", pack.bundle.bytes);
  const spec = file("boot", encode(JSON.stringify(["id.boot/v1", pack.plan])), "record");
  await f.add(spec, ["dependency"], [wire, f.wasm, f.demo, art]);
  await f.add(wire, ["dependency"]);
  f.rows.get(spec.id).bundle = wire.id;
  const server = { ...pack, variant: pack.plan.variant, trust, signer, read, authorize };
  const store = new Map(), reports = [];
  const openBoot = bootReader(() => ({ plan: pack.plan, store, trust, authorize,
    request: ids => serveBootPack(ids, server) }), report => reports.push(report));
  async function issue(version, meta = details) {
    const manifest = releaseManifest({ ...f.payload, boot: pack.id, builtIn: meta });
    await f.add(manifest, ["manifest"], [spec, f.source, platform, art, ...later]);
    f.rows.get(manifest.id).bootObject = spec.id;
    const binding = await f.publish(manifest, version);
    const pin = { binding: binding.id, target: manifest.id };
    return f.open({ version, pin }, { openBoot });
  }
  f.host.names.openBoot = openBoot;
  const first = await issue("2");
  return { ...f, first, issue, platform, art, wire, spec, store, reports, details, pack,
    index: builtInPublications(f.db) };
}
