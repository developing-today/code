// Pure browser WebGL 2 / 2D Canvas renderer for `engine.mjs` and `landscape.mjs`;
// invokes no Wasm guest ABI exports (see `../../roc-web-wasm/ABI.md` for ABI v1).
import {WIDTH, HEIGHT, bodyDiameter} from "./engine.mjs";
import {paintLandscape} from "./landscape.mjs";

// Each instance expands one position/velocity pair into two swept wings
// and a tapering body. At high density a point sprite keeps fill bounded.
function accelerated(canvas) {
  const gl = canvas.getContext("webgl2", {alpha:true, antialias:true, depth:false});
  if (!gl) return null;
  const program = gl.createProgram();
  function compile(type,source) {
    const shader=gl.createShader(type);
    gl.shaderSource(shader,source);
    gl.compileShader(shader);
    if(!gl.getShaderParameter(shader,gl.COMPILE_STATUS)) throw Error(gl.getShaderInfoLog(shader));
    gl.attachShader(program,shader);
    gl.deleteShader(shader);
  }
  compile(gl.VERTEX_SHADER, `#version 300 es
    layout(location=0) in vec4 bird;
    uniform float tick, scale, pointSize;
    out float brightness;
    void main(){
      if(pointSize>0.){
        gl_Position=vec4(bird.xy / vec2(600.,-375.) + vec2(-1.,1.),0.,1.);
        gl_PointSize=pointSize;
        brightness=.88+.2*fract(float(gl_VertexID)*.618034);
        return;
      }
      float seed=fract(float(gl_InstanceID)*0.618034);
      float wave=sin(tick * (.22+.14*seed) + seed*45.);
      float flap=.77+.23*wave;
      vec2 v=bird.zw/max(.01,length(bird.zw));
      if(length(v)<.1) v=vec2(1.,0.);
      vec2 perp=vec2(-v.y,v.x);
      int i=gl_VertexID;
      vec2 offset=vec2(0.);
      {
        float side=i<6 ? 1. : -1.;
        if(i<12){
          int k=i%6;
          if(k==0 || k==3) offset=vec2(.28,.0);
          if(k==1) offset=vec2(.05,side*.56*flap);
          if(k==2 || k==4) offset=vec2(-.62+.19*wave,side*flap);
          if(k==5) offset=vec2(-.22,side*.13);
        } else {
          offset=i==12? vec2(.5,0.):vec2(-.68,i==13?.135:-.135);
        }
      }
      vec2 p=bird.xy+(offset.x*v+offset.y*perp)*scale*(.71+.46*seed);
      gl_Position=vec4(p / vec2(600.,-375.) + vec2(-1.,1.),0.,1.);
      gl_PointSize=1.;
      brightness=.84+.22*seed+.08*wave;
    }`);
  compile(gl.FRAGMENT_SHADER,`#version 300 es
    precision mediump float;
    in float brightness;
    uniform vec3 ink;
    out vec4 pixel;
    void main(){ pixel=vec4(ink*brightness,1.); }`);
  gl.linkProgram(program);
  if(!gl.getProgramParameter(program,gl.LINK_STATUS)) throw Error(gl.getProgramInfoLog(program));
  gl.useProgram(program);
  const u=name=>gl.getUniformLocation(program,name);
  const scale=u("scale"), ink=u("ink"), tick=u("tick"), pointSize=u("pointSize");
  const buffer=gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER,buffer);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0,4,gl.FLOAT,false,16,0);
  return (flocks,size,total) => {
    gl.viewport(0,0,canvas.width,canvas.height);
    gl.clear(gl.COLOR_BUFFER_BIT);
    for(const f of flocks) {
      const c=parseInt(f.config.color.slice(1),16);
      gl.uniform3f(ink, (c>>16)/255, ((c>>8)&255)/255, (c&255)/255);
      const point=f.config.count>24000;
      gl.uniform1f(scale,size(f));
      gl.uniform1f(tick,f.tick%65536);
      gl.uniform1f(pointSize,point?Math.max(1,canvas.width/WIDTH*Math.min(1.5,bodyDiameter(total)*.7)):0);
      gl.bufferData(gl.ARRAY_BUFFER,f.data,gl.STREAM_DRAW);
      // For dense flocks draw a single stream. Hundreds of thousands of
      // single-point instances are prohibitively slow on software GL.
      gl.vertexAttribDivisor(0,point?0:1);
      if(point) gl.drawArrays(gl.POINTS,0,f.config.count);
      else gl.drawArraysInstanced(gl.TRIANGLES,0,15,f.config.count);
    }
  };
}

// Jitter each sampling bucket. A fixed stride could hide a whole group
// if it were a multiple of the number of split centers.
function index(i,n,limit) {
  return limit===n ? i : Math.floor((i+((i*73)%101)/101)*n/limit);
}
function flat(canvas) {
  const g=canvas.getContext("2d");
  return (flocks,size,total)=>{
    g.setTransform(canvas.width/WIDTH,0,0,canvas.height/HEIGHT,0,0);
    g.clearRect(0,0,WIDTH,HEIGHT);
    for(const f of flocks) {
      const {count,color}=f.config, a=f.data;
      const n=Math.min(count,Math.ceil(count*22000/total)), span=size(f);
      g.fillStyle=color;
      if (count>4000) {
        const d=Math.max(WIDTH/canvas.width,Math.min(1.8,bodyDiameter(total)*.7));
        for(let k=0;k<n;k++) {
          const i=4*index(k,count,n);
          g.fillRect(a[i]-d/2,a[i+1]-d/2,d,d);
        }
        continue;
      }
      g.beginPath();
      for(let k=0;k<n;k++) {
        const i=4*index(k,count,n), x=a[i], y=a[i+1];
        const s=(k*.618034)%1;
        const wave=Math.sin(f.tick*(.22+.14*s)+45*s);
        const speed=Math.hypot(a[i+2],a[i+3]);
        const r=span*(.71+.46*s)/(speed || 1);
        const u=speed?r*a[i+2]:r,v=r*a[i+3], p=.77+.23*wave;
        g.moveTo(x+u*.5,y+v*.5);
        g.lineTo(x+.05*u-.54*v*p,y+.05*v+.54*u*p);
        g.lineTo(x-.6*u-v*p,y-.6*v+u*p);
        g.lineTo(x-.2*u-.12*v,y-.2*v+.12*u);
        g.lineTo(x-.66*u,y-.66*v);
        g.lineTo(x-.2*u+.12*v,y-.2*v-.12*u);
        g.lineTo(x-.6*u+v*p,y-.6*v-u*p);
        g.lineTo(x+.05*u+.54*v*p,y+.05*v-.54*u*p);
        g.closePath();
      }
      g.fill("nonzero");
    }
  };
}

export function renderer(land,birds,sky,redraw) {
  const overlay=sky.getContext("2d");
  let draw, gpu=false, past=new WeakMap();
  function fallback(){
    // A canvas cannot switch from a lost WebGL context to a 2D context.
    const replacement=birds.cloneNode();
    birds.replaceWith(replacement);
    birds=replacement;
    draw=flat(birds);
    gpu=false;
  }
  try {
    draw=accelerated(birds);
    gpu=!!draw;
    if(!gpu) draw=flat(birds);
    else birds.addEventListener("webglcontextlost",()=>{fallback();redraw();},{once:true});
  } catch { fallback(); }
  const px=()=>WIDTH/sky.getBoundingClientRect().width;
  function resize() {
    const w=Math.max(1,Math.min(2400,Math.round(sky.clientWidth*Math.min(devicePixelRatio,2))));
    for (const canvas of [sky,land,birds]) {
      canvas.width=w;
      canvas.height=Math.round(w*HEIGHT/WIDTH);
    }
    const g=land.getContext("2d");
    g.setTransform(w/WIDTH,0,0,land.height/HEIGHT,0,0);
    paintLandscape(g);
    overlay.setTransform(w/WIDTH,0,0,sky.height/HEIGHT,0,0);
    redraw();
  }
  new ResizeObserver(resize).observe(sky);
  const idealSize=f=>Math.max(1,Math.min(1.85,px()*.8))*Math.max(2.1,Math.min(12,37/Math.pow(f.config.count,.29)));

  function trails(f,total) {
    const n=Math.min(f.config.count, Math.ceil(650*f.config.count/total));
    // The worker replaces the flock and transfers its buffer each tick.
    // Settings retain their identity until a different flight is loaded.
    let h=past.get(f.config);
    if(!h || h.n!==n || f.tick<h.tick) {
      h={n,frames:Array.from({length:11},()=>new Float32Array(n*2)),length:0,tick:-10,slot:0};
      past.set(f.config,h);
    }
    if(f.tick-h.tick>=3){
      h.tick=f.tick;
      h.slot=(h.slot+1)%h.frames.length;
      h.length=Math.min(h.frames.length,h.length+1);
      const line=h.frames[h.slot];
      for(let k=0;k<n;k++) {
        const i=index(k,f.config.count,n)*4;
        line[2*k]=f.data[i];
        line[2*k+1]=f.data[i+1];
      }
    }
    overlay.strokeStyle=f.config.color;
    overlay.lineWidth=Math.max(px()*.85,1);
    let last=h.frames[h.slot];
    for(let j=1;j<h.length;j++){
      const frame=h.frames[(h.slot-j+h.frames.length)%h.frames.length];
      overlay.beginPath();
      for(let k=0;k<n;k++) {
        overlay.moveTo(frame[2*k],frame[2*k+1]);
        overlay.lineTo(last[2*k],last[2*k+1]);
      }
      overlay.globalAlpha=.33*(1-j/h.frames.length);
      overlay.stroke();
      last=frame;
    }
    overlay.globalAlpha=1;
  }

  function markers(f,focus) {
    const g=overlay, {centers,start,mode,radius}=f.config;
    const unit=Math.min(3,Math.max(1,px()));
    const circle=(p,r)=>{g.beginPath();g.arc(p.x,p.y,r,0,Math.PI*2);};
    g.save();
    g.lineWidth=unit*1.2;
    g.setLineDash([4*unit,5*unit]);
    g.strokeStyle="#1829387d";
    if(mode==="route" && centers.length>1) {
      g.beginPath();
      for(const p of centers) g.lineTo(p.x,p.y);
      if(centers.length>2) g.closePath();
      g.stroke();
    }
    if(mode==="orbit") for(const p of centers){circle(p,radius);g.stroke();}
    g.setLineDash([]);
    g.textAlign="center";
    g.textBaseline="middle";
    g.font="650 "+(12*unit)+"px system-ui";
    centers.forEach((p,i)=>{
      const active=mode!=="route" || i===f.target;
      if(i===focus){
        circle(p,19*unit);g.strokeStyle="#fffbec";g.lineWidth=unit*1.5;g.stroke();
      }
      circle(p,13*unit);
      g.fillStyle=active?"#ffda95":"#142b40";
      g.lineWidth=unit*1.4;
      g.strokeStyle=active?"#142b40":"#fffbec";g.fill();g.stroke();
      g.fillStyle=active?"#142b40":"#ffffff";
      g.fillText(String(i+1),p.x,p.y);
    });
    g.translate(start.x,start.y);g.scale(unit,unit);
    g.fillStyle="#172e40";g.strokeStyle="#adf6df";g.lineWidth=1.6;
    g.beginPath();g.roundRect(-13,-13,26,26,6);g.fill();g.stroke();
    g.beginPath();g.moveTo(-4,7);g.lineTo(-4,-7);g.lineTo(7,-4);g.lineTo(-4,0);
    g.fillStyle=g.strokeStyle;g.fill();g.stroke();
    g.restore();
  }
  return {
    reset(){past=new WeakMap();},
    paint(world,focus,total){
      // Furthest body vertex is sqrt(.68²+.135²) times at most
      // 1.17 * span. Keep that vertex inside the physical radius.
      const maxSpan=bodyDiameter(total)/1.64;
      draw(world.flocks,f=>Math.min(maxSpan,idealSize(f)),total);
      overlay.clearRect(0,0,WIDTH,HEIGHT);
      if(world.trails) for(const f of world.flocks) trails(f,total);
      if(world.guides) markers(world.flocks[world.selected],focus);
      return gpu ? "WebGL 2" : (total>22000 ? "Canvas · drawing a sample" : "Canvas");
    },
  };
}
