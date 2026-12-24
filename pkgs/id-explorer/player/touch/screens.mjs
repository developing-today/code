// Every game that has a touch screen, by app id.
import { arcade } from "./arcade.mjs";
import { puzzles } from "./puzzles.mjs";
import { tables } from "./tables.mjs";

export const screens = { ...puzzles, ...arcade, ...tables };
