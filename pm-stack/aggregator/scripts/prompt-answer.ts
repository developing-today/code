#!/usr/bin/env bun
// Writes the answer for one PM-stack prompt back to the aggregator, for the
// lane that claimed its `kind: prompt` fleet task (#10032 S1). The task's
// payload names the prompt id in `prompt.id`; run the prompt, then:
//
//   bun run scripts/prompt-answer.ts <prompt-id> --answer-file answer.md
//   bun run scripts/prompt-answer.ts <prompt-id> --error "why it could not be answered"
//
// --base defaults to the aggregator's loopback listener. Exits 0 only when
// the aggregator reads the prompt back as answered (or failed, for --error);
// 1 when the write did not land; 2 on a usage error. Nothing is sent before
// every argument has parsed and the answer file has been read.
import { readFile } from "node:fs/promises";
import {
  PROMPT_ANSWER_USAGE,
  type PromptOutcome,
  parsePromptAnswerArgs,
  sendPromptAnswer,
} from "../src/prompt-answer.ts";

const parsed = parsePromptAnswerArgs(process.argv.slice(2));
if (!parsed.ok) {
  console.error(`prompt-answer: ${parsed.error}`);
  console.error(PROMPT_ANSWER_USAGE);
  process.exit(2);
}
const args = parsed.value;

let outcome: PromptOutcome;
if (args.error !== undefined) {
  outcome = { kind: "failed", error: args.error };
} else if (args.answerFile !== undefined) {
  let text: string;
  try {
    text = await readFile(args.answerFile, "utf8");
  } catch (err) {
    console.error(`prompt-answer: cannot read ${args.answerFile}: ${err instanceof Error ? err.message : err}`);
    process.exit(2);
  }
  if (text.trim() === "") {
    console.error(`prompt-answer: ${args.answerFile} is empty`);
    process.exit(2);
  }
  outcome = { kind: "answered", answer: text };
} else {
  outcome = { kind: "answered", answer: args.answer as string };
}

const result = await sendPromptAnswer(fetch, args.base, args.id, outcome);
if (!result.ok) {
  console.error(`prompt-answer: ${result.error}`);
  process.exit(1);
}
console.log(JSON.stringify({ id: args.id, status: result.status }));
