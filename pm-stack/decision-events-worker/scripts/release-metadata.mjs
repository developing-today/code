const FULL_SHA = /^[0-9a-f]{40}$/;

export function releaseMetadata(commit) {
  if (typeof commit !== "string" || !FULL_SHA.test(commit)) {
    throw new TypeError("release commit must be a full lowercase 40-character SHA");
  }

  return {
    tag: `git-${commit.slice(0, 12)}`,
    message: `GitHub Actions release ${commit}`,
  };
}
