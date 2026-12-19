import { RunSession, canonicalRunJson } from "../../id/examples/roc-web-wasm/web/live-session.mjs";

export const viewer="u-"+"1".repeat(64);
export const id="trio-drop", build="d".repeat(64);
export const issuer="https://id-launchpad.developing-today.workers.dev";
const hex=bytes=>Buffer.from(bytes).toString("hex");
const digest=async bytes=>hex(await crypto.subtle.digest("SHA-256",bytes));
const encode=value=>new TextEncoder().encode(value);
const hash=value=>digest(encode(canonicalRunJson(value)));
export function guest() {
  let score=0;
  return {
    update(seat,text) { if (text==="x") score+=5; },
    snapshot:()=>JSON.stringify({score}),
    records:()=>({score,app_result:{score,summary:"private",outcome:"finished"}}),
  };
}

export function recorded() {
  const game=guest();
  let clock=1000;
  const run=new RunSession({appId:id,appVersion:1,buildSha256:build,modeRoot:"player",guest:game,
    offline:true,clock:()=>++clock,settings:{appVersion:1},participants:[{seat:1,playerId:viewer}]});
  run.start({paused:true,payload:{restartedFromRunId:"private"}});
  run.resume({reason:"begin_input"});
  run.input("x",{actorType:"human"});
  run.tick({interval:100});
  run.end({reason:"finished"});
  return run.exportBundle();
}

export async function signer() {
  const pair=await crypto.subtle.generateKey("Ed25519",true,["sign","verify"]);
  const key=await crypto.subtle.exportKey("raw",pair.publicKey);
  const keyId=await digest(key), algorithm="Ed25519";
  const keys={issuer,keys:[{keyId,algorithm,publicKey:hex(key)}]};
  async function sign(proof,observation) {
    const result={format:"id.run.receipt/v1",appId:id,buildSha256:build,runId:proof.header.runId,issuer,playerId:viewer,mode:observation?"live":"replay",...(observation?{observation}:{}),
      score:5,gameMode:"solo",metric:"points",revision:"f".repeat(40),settings:proof.header.settings,receivedAt:1700000000000,elapsedMs:100,
      validatorSha256:"c".repeat(64),evidenceSha256:await hash(proof)};
    const signed={...result,resultId:await hash(result)};
    const bytes=encode("id.run.receipt/v1\n"+canonicalRunJson(signed));
    const signature=hex(await crypto.subtle.sign("Ed25519",pair.privateKey,bytes));
    return {...signed,signature:{algorithm,keyId,signature}};
  }
  return {keys,sign};
}
