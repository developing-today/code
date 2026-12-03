export interface QualityLinks {
  contributingPrs: string[];
  revertedBy: string[];
  redoneBy: string[];
}

export function parseQualityLinks(_body: string): QualityLinks | null {
  return null;
}
