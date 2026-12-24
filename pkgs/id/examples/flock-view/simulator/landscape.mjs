// The background is redrawn only when the viewport changes. A repeatable
// shoreline keeps the terrain under a dragged point fixed across rotations.
// Pure Canvas 2D backdrop for `engine.mjs`; invokes no Wasm guest ABI
// exports (see `../../roc-web-wasm/ABI.md` for `roc-web-wasm` ABI v1).
export function paintLandscape(ctx) {
  let seed = 1734;
  function random() {
    seed = (Math.imul(1664525,seed) + 1013904223) >>> 0;
    return seed / 4294967296;
  }
  const {sin,cos,PI} = Math;
  const stop = (gradient, colors) => {
    for (const [at, color] of colors) gradient.addColorStop(at, color);
    return gradient;
  };
  const fill = (color, x=0,y=0,w=1200,h=750) => {
    ctx.fillStyle=color;
    ctx.fillRect(x,y,w,h);
  };
  const disk = (x,y,r,color) => {
    ctx.beginPath();
    ctx.arc(x,y,r,0,PI*2);
    ctx.fillStyle=color;
    ctx.fill();
  };
  const shape = (xy,color) => {
    ctx.beginPath();
    for(let i=0;i<xy.length;i+=2) ctx.lineTo(xy[i],xy[i+1]);
    ctx.closePath();
    ctx.fillStyle=color;
    ctx.fill();
  };

  fill(stop(ctx.createLinearGradient(0,0,0,620),[
    [0,"#577f9d"],[.32,"#96b8c8"],[.57,"#ecd0bd"],[.78,"#ffc89b"],[1,"#ff9d77"]
  ]));
  const sunX=898,sunY=386;
  fill(stop(ctx.createRadialGradient(sunX,sunY,42,sunX,sunY,425),[
    [0,"#ffe9aa"],[.34,"#ffdb9390"],[1,"#fff0b000"]
  ]));
  disk(sunX,sunY,63,"#fff5cc");
  for(let i=0;i<140;i++) {
    const x=1200*random(),y=15+random()*395;
    disk(x,y,random()*.85+.15,"#fffae89c");
  }
  // Wind-sheared clouds, with lit undersides.
  for(let k=0;k<26;k++) {
    const x=random()*1250-100,y=55+random()*420,w=36+random()*230;
    const color=y<255 ? "#ebeeed30" : "#ffebe058";
    for(let j=0;j<5;j++) {
      const t=x+random()*w*.42, h=y+random()*15, a=w*random();
      shape([t,h,t+a*.3,h-3-random()*5,t+a,h-3,t+a*1.36,h,t+a*.6,h+1],color);
    }
    fill("#fff4e551",x,y+14,w*.93,1);
  }
  const water=602;
  fill(stop(ctx.createLinearGradient(0,water,0,750),[
    [0,"#ffcf9f"],[.29,"#c4afb1"],[1,"#5c8499"]
  ]),0,water);
  for(let i=0;i<1550;i++) {
    const x=1200*random(),y=water+random()*150;
    const shine=Math.abs(x-sunX)<random()*(28+(y-water)*.64);
    fill(shine ? "#fff5becc" : i%2 ? "#4665802b" : "#ffe6cf55",x,y,1+random()*42,random()*1.8);
  }
  function ridge(points, floor, color, rough, trees=0) {
    const path=[0,floor];
    let noise=0;
    for(let j=2;j<points.length;j+=2) {
      const [x0,y0,x1,y1]=points.slice(j-2,j+2);
      for(let x=x0;x<x1;x+=2) {
        noise=.78*noise+(random()-.5)*rough;
        const y=y0+(y1-y0)*(x-x0)/(x1-x0)+noise+rough*(.9*sin(x*.07)+.26*cos(x*.33));
        path.push(x,y);
        if(trees && y<floor && random()<.52) {
          const h=trees*(.15+.85*random()), w=h*.19;
          shape([x-w,y+4,x-w*.42,y-.41*h,x-w*.7,y-.33*h,x,y-h,x+w*.64,y-.34*h,x+w*.38,y-.42*h,x+w,y+4],color);
        }
      }
    }
    path.push(1200,points.at(-1),1200,floor);
    shape(path,color);
  }
  ridge([0,447,86,470,205,413,245,447,329,472,414,438,537,509,597,468,673,510,787,455,909,513,1050,468,1200,409],water,"#bb8d90",6);
  ridge([0,462,51,428,133,479,219,501,317,458,420,499,466,490,619,554,763,506,826,531,1034,492,1200,465],water,"#987f90",4);
  ridge([0,448,110,502,189,509,289,548,364,513,470,563,610,581,730,550,809,566,965,543,1148,500,1200,494],water,"#71728a",2.3);
  ridge([0,469,51,492,119,513,214,529,305,567,417,577,527,603,710,608,841,623,974,588,1105,529,1200,512],608,"#4c6075",2,9);
  ridge([0,514,176,574,235,599,378,617,503,642,602,650,725,680,881,659,1010,614,1200,554],632,"#304c60",1.5,19);
  ridge([0,617,109,665,263,697,422,761,800,792,940,734,1090,697,1200,631],760,"#162f42",3,43);
  ridge([0,659,166,737,391,806,882,809,1111,746,1200,683],765,"#102536",2,67);
  // Grain is fixed in world space, not regenerated per tick.
  for(let i=0;i<14000;i++) {
    fill(i%2 ? "#fff9da12" : "#0016320c",random()*1200,random()*750,random()*1.5+.3,1);
  }
}
