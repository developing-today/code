import { midway } from "../midway.mjs";
import { draw as playhouse } from "./playhouse.mjs";
// Painting a guest view must never send an order or advance a clock.
import { wireBoard } from "./tap.mjs";
import { draw as boards } from "./boards.mjs";
import { draw as cards } from "./cards.mjs";
import { draw as dice } from "./dice.mjs";
import { draw as casino } from "./casino.mjs";
import { draw as arcade } from "./arcade.mjs";
import { draw as consoleGames } from "./console.mjs";

const renderers = { boards, cards, dice, casino, arcade, console: consoleGames };

export function clubBoard(gameId,send) {
  const canvas = document.createElement("canvas");
  canvas.width = 480;
  canvas.height = 288;
  canvas.className = "midway-scene club-art";
  canvas.setAttribute("aria-hidden","true");
  if (send) wireBoard(canvas,gameId,()=>canvas.closest(".plain-pre")?.textContent || "",send);
  const ctx = canvas.getContext("2d", {alpha:false});
  return (pre,id,family,enabled,style)=>{
    if (!pre || !ctx || (!midway.get(id)?.playhouse && !Object.hasOwn(renderers,family))) return false;
    if (!enabled) return true;
    const lines = pre.textContent.split("\n");
    const density=pre.isConnected ? Math.max(1,Math.min(3,window.devicePixelRatio||1)) : Number(pre.dataset.scale||1);
    if (canvas.width!==Math.round(480*density)) {
      canvas.width=Math.round(480*density);
      canvas.height=Math.round(288*density);
    }
    canvas.midwayFigures=[];
    ctx.save();
    ctx.setTransform(canvas.width/480,0,0,canvas.height/288,0,0);
    let region;
    try {
      ctx.fillStyle="#10182b";
      ctx.fillRect(0,0,480,288);
      ctx.beginPath();
      region=midway.get(id)?.playhouse
        ? playhouse(ctx,id,lines,style)
        : renderers[family](ctx,id,lines);
    } catch (error) {
      // The original Roc view still works if the layout changes.
      console.warn("Using the text board for "+id,error);
      return false;
    } finally {
      ctx.restore();
    }
    if (!Array.isArray(region)) return false;
    const [first,last] = region;
    if (!Number.isInteger(first) || !Number.isInteger(last)
      || first<1 || last<first || last>=lines.length) return false;
    // Fleet Five's tactical dashboard includes role, voyage, cargo and
    // hold details in the same rows as the dice. Retain the full visible
    // text alongside the optional canvas; do not undo the tactical UI.
    if (id==="fleet-five") {
      pre.replaceChildren(canvas,lines.join("\n"));
      return true;
    }
    const title=document.createElement("span");
    title.className="midway-title";
    title.textContent=lines[0];
    const hidden=document.createElement("span");
    hidden.className="midway-source";
    hidden.textContent="\n"+lines.slice(first,last+1).join("\n")+(last+1<lines.length?"\n":"");
    const heading=first>1 ? "\n"+lines.slice(1,first).join("\n") : "";
    pre.classList.add("illustrated");
    pre.replaceChildren(title,heading,hidden,canvas,lines.slice(last+1).join("\n"));
    return true;
  };
}
