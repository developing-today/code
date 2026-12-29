// One ranking boundary for both shard reduction and browser standings.
// Live vs replay is evidence about a run, not a different competition.
// Legacy rows lack a signed settings digest. Keep them apart from newer rows.
export function competitionKey(receipt, cohort) {
  const {issuer, appId, revision, abi, buildSha256, validatorSha256, gameMode, settingsHash} = receipt;
  return JSON.stringify([issuer, appId, revision, abi, buildSha256, validatorSha256, gameMode,
    settingsHash, settingsHash ? null : receipt.settings, cohort, receipt.scoringPolicy]);
}
