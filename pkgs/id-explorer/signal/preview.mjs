// Synchronous store art. Each frame is a real board after a few repairs.
import { puzzle, arms, powered, hint, turn } from "./model.mjs";

export function preview(index, width) {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = Math.round(width * .6);
  const g = canvas.getContext("2d");
  g.scale(width / 1000, width / 1000);
  const frame = [0,1,2].includes(index) ? index : 0;
  const game = puzzle([1,7,22][frame]);
  const glow = ["#70f4da","#97ceff","#e0a1ff"][frame];
  while (powered(game).size < game.tiles.length * [.65,.7,.85][frame]) turn(game,hint(game).i);
  const active = powered(game);

  const gradient = g.createLinearGradient(0,0,900,620);
  gradient.addColorStop(0,"#102d49");
  gradient.addColorStop(.38,"#091930");
  gradient.addColorStop(1,"#312350");
  g.fillStyle = gradient;
  g.fillRect(0,0,1000,600);
  const circle = (x,y,r,color) => {
    g.fillStyle = color;
    g.beginPath();
    g.arc(x,y,r,0,Math.PI*2);
    g.fill();
  };
  for (let i=0; i<100; i++) circle(i*179%1001,i*i*11%601,1+i%3/2,"#bde4f999");
  for (const [x,y,r] of [[68,120,67],[962,505,100]]) {
    g.save();
    g.translate(x,y);
    g.rotate(-.38);
    const fill = g.createRadialGradient(-r*.5,-r*.55,1,0,0,r);
    fill.addColorStop(0,glow);
    fill.addColorStop(.6,"#567fbb");
    fill.addColorStop(1,"#403979");
    circle(0,0,r,fill);
    g.strokeStyle="#ffcf89";
    g.lineWidth=4;
    g.beginPath();
    g.ellipse(0,0,1.65*r,r*.28,0,-.5,Math.PI+.5);
    g.stroke();
    g.restore();
  }
  const step = 540/game.size;
  g.translate(230,30);
  for (const [i, mask] of game.tiles.entries()) {
    const lit = active.has(i), star = i===game.source;
    const color = star ? "#ffce7e" : lit ? glow : "#8aa2bf";
    g.save();
    g.translate((i%game.size+.5)*step,(Math.floor(i/game.size)+.5)*step);
    g.scale(step/100,step/100);
    g.beginPath();
    g.roundRect(-49,-49,98,98,8);
    g.fillStyle = star ? "#533741" : lit ? "#17405a" : "#1b2e4b";
    g.fill();
    g.strokeStyle="#6089ac77";
    g.lineWidth=1;
    g.stroke();
    g.strokeStyle=color;
    g.lineWidth=5;
    if (lit) {
      g.shadowBlur=7;
      g.shadowColor=color;
    } else g.setLineDash([7,4]);
    g.beginPath();
    for (let d=0; d<4; d++) if (mask & arms[d]) {
      g.moveTo(0,0);
      g.lineTo([0,50,0,-50][d],[-50,0,50,0][d]);
    }
    g.stroke();
    g.setLineDash([]);
    g.shadowBlur=0;
    circle(0,0,star ? 23 : 12,"#071629");
    g.lineWidth=3;
    g.stroke();
    if (star) {
      g.fillStyle = color;
      g.beginPath();
      for (let k=0;k<8;k++) {
        const a=k*Math.PI/4, r=k%2 ? 6 : 20;
        g.lineTo(Math.cos(a)*r,Math.sin(a)*r);
      }
      g.fill();
    } else if (lit) circle(0,0,6,color);
    g.restore();
  }
  return canvas;
}
