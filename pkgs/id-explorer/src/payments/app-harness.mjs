// #32570. Create both ends inside the authenticated private host. Keep
// the app delegate, wallet, policy controls and message ports off the guest.
import { readerPrompt } from "../../player/isolation/reader-prompt.mjs";
import { readerControls } from "../../player/isolation/condition-wallet.mjs";
import { openConnectedRelease } from "../../player/isolation/release-client.mjs";
import { isAdmissionBroker } from "../named-release.mjs";
import { releaseReader } from "../release-service.mjs";
import { releaseCurrencyEffects } from "./release-currency.mjs";

function check(ok) {
  if (!ok) throw Error("reader-unavailable");
}

export async function openReaderHarness(query, {
  reader, readers, broker, registry, current, attach, harness, currency,
}) {
  const { port1, port2 } = new MessageChannel();
  let service;
  try {
    check(isAdmissionBroker(broker) && current());
    const { release, binding } = broker;
    const { publisher, app, buildSha256 } = release;
    const identity = Object.freeze({ publisher, app, buildSha256 });
    service = attach(port1);
    const { wallet, runtime } = await harness(reader, identity, service.signal);
    const bindingCurrent = () => current() && !service.signal.aborted && !wallet.signal.aborted &&
      !release.signal.aborted && registry.resolve(binding.app)?.id === binding.id;
    const live = () => bindingCurrent() && release.current();
    const refresh = async () => {
      check(live() && await releaseReader(service, release) === reader && live());
    };
    check(live());
    const launchDelegate = Object.freeze({
      binding, current: live, bindingCurrent,
      witnessed: (at, prior, signer) => registry.asOfTime(binding.app, at, prior)?.key === signer,
      async record(subject) {
        await refresh();
        const signature = await broker.record(subject);
        await refresh();
        return signature;
      },
    });
    const escalation = runtime.escalation && {
      ...runtime.escalation, appKey: binding.key,
      currency: currency?.permissions ? releaseCurrencyEffects(service, broker, currency) : undefined,
    };
    if (escalation?.display !== undefined) {
      check(!escalation.prompt);
      const lifetime = AbortSignal.any([service.signal, wallet.signal, release.signal,
        ...[runtime.signal, runtime.releaseSignal].filter(Boolean)]);
      escalation.prompt = readerPrompt(escalation.display, identity, query.name, lifetime, live);
      delete escalation.display;
    }
    const controls = readerControls(wallet, reader, identity, {
      ...runtime, reader, home: readers.home, authority: readers.authority, pins: readers.pins,
      releaseSignal: AbortSignal.any([service.signal, ...[runtime.releaseSignal].filter(Boolean)]),
      launchDelegate, escalation,
    });
    const player = await openConnectedRelease(port2, query, controls);
    await refresh();
    return player;
  } catch {
    service?.disconnect();
    port1.close();
    port2.close();
    throw Error("reader-unavailable");
  }
}
