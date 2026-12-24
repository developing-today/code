import test from "node:test";
import assert from "node:assert/strict";
import {PairingStartGate, pairingErrorKind, pairingErrorMessage, recoverPairingApproval} from "../store/pairing-recovery.mjs";

test("pairing errors preserve distinct wrong, expired, and rate-limited recovery",()=>{
  const wrong={code:"pairing_code_wrong",message:"server detail"};
  const expired={code:"pairing_code_expired",message:"server detail"};
  const limited={code:"pairing_rate_limited",message:"server detail"};
  assert.equal(pairingErrorKind(wrong),"wrong");
  assert.match(pairingErrorMessage(wrong),/incorrect/);
  assert.equal(pairingErrorKind(expired),"expired");
  assert.match(pairingErrorMessage(expired),/expired/);
  assert.equal(pairingErrorKind(limited),"rate-limited");
  assert.match(pairingErrorMessage(limited),/Wait a few minutes/);
  assert.equal(pairingErrorKind({code:"network_error",message:"offline"}),"other");
});

test("wrong and expired approvals clear the code and prevent replay",()=>{
  for (const [code,expected] of [
    ["pairing_code_wrong",/incorrect/],
    ["pairing_code_expired",/expired/],
  ]) {
    const field={value:"123456"};
    const submit={disabled:false};
    assert.match(recoverPairingApproval({code},field,submit),expected);
    assert.equal(field.value,"");
    assert.equal(submit.disabled,true);
  }
  const field={value:"123456"};
  const submit={disabled:false};
  assert.equal(recoverPairingApproval({code:"other"},field,submit),null);
  assert.equal(field.value,"123456");
  assert.equal(submit.disabled,false);
});

test("rate-limited starts stay blocked until the retry window ends",()=>{
  const gate=new PairingStartGate();
  assert.equal(gate.canStart(1000),true);
  gate.blockFor(30,1000);
  assert.equal(gate.canStart(30999),false);
  assert.equal(gate.remainingMs(30999),1);
  assert.equal(gate.canStart(31000),true);
});

test("retry delay is bounded and repeated rate limits only extend the block",()=>{
  const gate=new PairingStartGate();
  gate.blockFor(900,1000);
  assert.equal(gate.blockedUntil,301000);
  gate.blockFor(3,2000);
  assert.equal(gate.blockedUntil,301000);
  gate.blockFor(3,400000);
  assert.equal(gate.blockedUntil,403000);
});
