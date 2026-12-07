type CandidateType = 'host' | 'srflx' | 'prflx' | 'relay';

/** The path a direct link is actually using, as the candidate types at each end. */
export async function selectedPair(
  pc: RTCPeerConnection,
): Promise<{ local?: CandidateType; remote?: CandidateType } | undefined> {
  const stats = await pc.getStats();
  let pairId: string | undefined;
  stats.forEach((s) => {
    if (s.type === 'transport' && s.selectedCandidatePairId) pairId = s.selectedCandidatePairId;
  });
  stats.forEach((s) => {
    if (!pairId && s.type === 'candidate-pair' && s.nominated && s.state === 'succeeded')
      pairId = s.id;
  });
  const pair = pairId ? stats.get(pairId) : undefined;
  if (!pair) return undefined;
  const typeOf = (id?: string): CandidateType | undefined =>
    id ? stats.get(id)?.candidateType : undefined;
  return { local: typeOf(pair.localCandidateId), remote: typeOf(pair.remoteCandidateId) };
}
