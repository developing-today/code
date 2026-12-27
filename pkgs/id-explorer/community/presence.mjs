// Presence is an explicit command stream. The server expires leases on its
// clock. Client start time orders successive launches and is never a TTL.
export function presenceClient(send, {now=Date.now, uuid=()=>globalThis.crypto?.randomUUID?.()}={}) {
  let last = 0;
  return function launch({id, shard, owner}) {
    const session=uuid();
    const started=last=Math.max(now(),last+1);
    let revision=0, closed=false, pending=false;
    function command(op) {
      // Older clients without a secure UUID source retain the v1 protocol.
      const lease=session ? {session,started,revision:++revision} : undefined;
      return {op,id,shard,owner,...(lease && {lease})};
    }
    return {
      async ping() {
        if (closed || pending) return;
        pending=true;
        try {
          const ack=await send(command("ping"));
          if (ack?.applied===false) closed=true;
        } catch (error) {
          if (closed) return;
          // Keep leave available if the acknowledgement was lost. Do not
          // retransmit an opening command on an uncertain outcome.
          throw error;
        } finally {
          pending=false;
        }
      },
      async leave() {
        if (closed) return;
        closed=true;
        // Do not await a pending ping. The final revision supersedes it.
        return send(command("leave"));
      },
    };
  };
}
