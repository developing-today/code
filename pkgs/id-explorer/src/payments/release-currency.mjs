// #32554 / #32555. A private, authenticated host can give the app the
// currency methods only. Neither the publisher broker nor the wallet crosses
// the release service. The wallet is selected by the platform for the reader.
import { issueWalletGrants } from "./wallet-grants.mjs";
import { brokerAdmission, isAdmissionBroker } from "../named-release.mjs";
import { releaseReader } from "../release-service.mjs";
import { createCurrencyLibrary } from "./currency-library.mjs";
import { publicKey } from "./stage.mjs";

function requireLive(ok) {
  if (!ok) throw Error("Currency session unavailable");
}

export async function releaseCurrency(service, broker, host) {
  return library(service, broker, host);
}

// This callback belongs on the trusted host side of the permission port.
// An app supplies a request only. The exact installed receipt and the
// liveness check come from the channel, never from the request.
export function releaseCurrencyEffects(service, broker, host) {
  requireLive(host.permissions && isAdmissionBroker(broker));
  return async ({ cap, args, receipt, session, valid, signal, launch }) => {
    requireLive(valid() && !signal.aborted && args && Object.getPrototypeOf(args) === Object.prototype);
    const effect = { receipt, session, launch, valid: () => !signal.aborted && valid() };
    const { api, owner } = await library(service, broker, host, effect);
    if (cap === "currency.charge") return api.charge(args);
    requireLive(cap === "currency.balance.read" && Object.keys(args).length === 1);
    return api.balance.read({ unit: args.unit, account: owner });
  };
}

async function library(service, broker, host, effect) {
  requireLive(isAdmissionBroker(broker));
  const { release, currency, binding } = broker;
  const { env, walletFor } = host;
  const reader = await releaseReader(service, release);
  const owner = await walletFor(reader);
  requireLive(publicKey(owner));

  // Check the connected reader, wallet and ledger's own app projection.
  // Even a second valid admission of the same app is a different lease.
  async function current() {
    requireLive((!effect || effect.valid()) && !service.signal.aborted && release.current() &&
      env.APP_BINDINGS?.resolve(binding.app)?.id === binding.id &&
      await walletFor(reader) === owner && await releaseReader(service, release) === reader &&
      !service.signal.aborted && release.current() && (!effect || effect.valid()));
  }
  await current();
  const issued = host.permissions ? await issueWalletGrants(host.permissions, binding, owner,
    brokerAdmission(broker), current, effect, reader) : null;
  const { app } = createCurrencyLibrary({
    ...host, env, user: () => owner,
    capability(request) {
      if (issued && ["charge", "balance.read"].includes(request.kind)) return issued(request);
      return host.capability(request);
    },
    async app() {
      await current();
      return currency.app();
    },
    async signApp(...args) {
      await current();
      const proof = await currency.signApp(...args);
      await current();
      return proof;
    },
  });
  return effect ? { api: app, owner } : app;
}
