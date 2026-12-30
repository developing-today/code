import { performance } from "node:perf_hooks";
import type { BoardItem } from "../src/model.ts";
import { renderBoardBody } from "../src/render-board.ts";

const sizes = [250, 950, 2_000, 5_000];
const repetitions = 9;

function boardWithDoneCards(count: number): BoardItem[] {
  return Array.from({ length: count }, (_, index) => ({
    id: `kaneo:code/bench-${index}`,
    title: `Benchmark card ${index}`,
    repo: "developing-today/code",
    source: "kaneo",
    status: "done",
    links: [],
  }));
}

for (const count of sizes) {
  const board = boardWithDoneCards(count);
  const render = () => renderBoardBody(board, new Map());
  for (let i = 0; i < 3; i++) render();

  const samples: number[] = [];
  for (let i = 0; i < repetitions; i++) {
    const start = performance.now();
    render();
    samples.push(performance.now() - start);
  }
  samples.sort((a, b) => a - b);
  console.log(JSON.stringify({ cards: count, repetitions, median_ms: +samples[4].toFixed(3) }));
}
