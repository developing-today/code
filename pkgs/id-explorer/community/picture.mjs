// The editor is local. A public original can be attached by its graph ID.
// Edits are flattened to a new raster only for download or the composer.
const clamp = (n,lo,hi)=>Math.min(hi,Math.max(lo,n));
const center = (a,b)=>({x:(a.x+b.x)/2,y:(a.y+b.y)/2});
const distance = (a,b)=>Math.hypot(b.x-a.x,b.y-a.y);
const rectangle = (a,b)=>({
  x:Math.min(a.x,b.x), y:Math.min(a.y,b.y),
  w:Math.abs(a.x-b.x), h:Math.abs(a.y-b.y),
});

function node(tag, text, className) {
  const el = document.createElement(tag);
  if (text) el.textContent=text;
  if (className) el.className=className;
  return el;
}

function control(name, click, text=name) {
  const button=node("button",text);
  button.type="button";
  button.title=name;
  button.setAttribute("aria-label",name);
  button.onclick=click;
  return button;
}

// Fit the source into a bounded canvas, including tall phone photos.
// Store a history of strokes and crop coordinates instead of pixel copies.
function editor(image) {
  const w=image.naturalWidth || image.width, h=image.naturalHeight || image.height;
  const ratio=Math.min(1,4096/Math.max(w,h),Math.sqrt(8e6/(w*h)));
  const bitmap=node("canvas");
  bitmap.width=Math.max(1,Math.round(w*ratio));
  bitmap.height=Math.max(1,Math.round(h*ratio));
  const ctx=bitmap.getContext("2d");
  const whole={x:0,y:0,w:bitmap.width,h:bitmap.height};
  const history=[];
  let crop=whole;
  function ink({color,size,points}) {
    ctx.save();
    ctx.beginPath();
    ctx.rect(crop.x,crop.y,crop.w,crop.h);
    ctx.clip();
    ctx.lineCap=ctx.lineJoin="round";
    ctx.lineWidth=size;
    ctx.strokeStyle=color;
    ctx.beginPath();
    const [start]=points;
    ctx.moveTo(start.x,start.y);
    if (points.length===1) ctx.lineTo(start.x+.01,start.y);
    for (let i=1;i<points.length;i++) ctx.lineTo(points[i].x,points[i].y);
    ctx.stroke();
    ctx.restore();
  }
  function replay() {
    crop=whole;
    ctx.clearRect(0,0,whole.w,whole.h);
    ctx.drawImage(image,0,0,whole.w,whole.h);
    for (const step of history) {
      if (step.crop) crop=step.crop;
      else ink(step);
    }
  }
  replay();
  async function file() {
    const result=node("canvas");
    const {x,y,w,h}=crop;
    result.width=w;
    result.height=h;
    result.getContext("2d").drawImage(bitmap,x,y,w,h,0,0,w,h);
    const encode=(type)=>new Promise(resolve=>result.toBlob(resolve,type,.92));
    let blob=await encode("image/png");
    if (blob && blob.size>8*1024*1024) blob=await encode("image/jpeg");
    if (!blob) throw Error("Couldn't save the picture. Try a smaller crop.");
    return new File([blob],blob.type==="image/png" ? "picture.png" : "picture.jpg",{type:blob.type});
  }
  return {
    bitmap, file,
    get bounds(){return crop;},
    get edited(){return history.length>0;},
    get full(){return history.length>=100;},
    add(step){history.push(step);if(step.crop) crop=step.crop;else ink(step);},
    undo(){history.pop();replay();},
  };
}

export function openPicture(root, image, {signal, href, id, attach, local=false}) {
  if (signal.aborted || root.querySelector("dialog.picture-viewer")) return;
  const edit=editor(image);
  const modal=node("dialog",null,"picture-viewer");
  modal.setAttribute("aria-label","Picture viewer");
  const bar=node("div",null,"picture-bar");
  const zoomLabel=node("output");
  const close=control("Close",()=>modal.close(),"×");
  const fitButton=control("Fit",fit);
  const plus=control("Zoom in",()=>zoomBy(1.5),"+");
  const minus=control("Zoom out",()=>zoomBy(1/1.5),"−");
  bar.append(minus,zoomLabel,plus,fitButton,close);
  const stage=node("div",null,"picture-stage");
  stage.tabIndex=0;
  stage.setAttribute("aria-label","Picture. Use plus, minus and arrow keys to zoom and pan.");
  const canvas=node("canvas");
  const ctx=canvas.getContext("2d");
  stage.append(canvas);
  const info=node("div",null,"picture-hint");
  info.setAttribute("role","status");
  const tools=node("div",null,"picture-bar");
  const options=node("div",null,"picture-bar picture-options");
  const pan=control("Pan",()=>mode("pan"));
  const crop=control("Crop",()=>mode("crop"));
  const draw=control("Draw",()=>mode("draw"));
  const undo=control("Undo",()=>{
    edit.undo();
    mode(tool==="draw" ? "draw" : "pan");
    fit();
  });
  tools.append(pan,crop,draw,undo);
  const apply=control("Apply crop",()=>{
    if (selection && !apply.disabled) {
      edit.add({crop:selection});
      mode("pan");
      fit();
    }
  });
  const colours=node("div",null,"picture-colours");
  const width=node("input");
  width.type="range";
  width.min="1";
  width.max="18";
  width.value="4";
  width.setAttribute("aria-label","Pen width");
  let color;
  for (const [name,hex] of [["Coral","#ff5c58"],["Gold","#ffcf41"],["Mint","#45ecc2"],["White","#fff"],["Black","#101522"]]) {
    const swatch=control(name,()=>{
      color=hex;
      for (const button of colours.children) button.setAttribute("aria-pressed",String(button===swatch));
    },"");
    swatch.style.setProperty("--ink",hex);
    colours.append(swatch);
  }
  colours.firstChild.click();
  options.append(colours,width,apply);
  const actions=node("div",null,"picture-bar picture-actions");
  const download=control("Download",()=>save(false));
  const use=control(local ? "Use edits" : "Add to message",()=>save(true));
  actions.append(download);
  if (attach) actions.append(use);
  modal.append(bar,stage,info,options,tools,actions);
  root.append(modal);
  let tool="pan", zoom=1, x=0, y=0, scale=1, left=0, top=0, selection, stroke, busy=false;
  let gesture, lastTap, frame;
  const fingers=new Map();
  const point=e=>{
    const r=stage.getBoundingClientRect();
    return {x:e.clientX-r.left,y:e.clientY-r.top};
  };
  const pixels=p=>{
    const b=edit.bounds;
    return {x:clamp(Math.round((p.x-left)/scale)+b.x,b.x,b.x+b.w),
      y:clamp(Math.round((p.y-top)/scale)+b.y,b.y,b.y+b.h)};
  };
  function fit() {
    x=y=0;
    zoom=1;
    render();
  }
  function zoomBy(factor,at={x:stage.clientWidth/2,y:stage.clientHeight/2},to=at) {
    const next=clamp(zoom*factor,1,12);
    x=to.x-stage.clientWidth/2-(at.x-stage.clientWidth/2-x)*next/zoom;
    y=to.y-stage.clientHeight/2-(at.y-stage.clientHeight/2-y)*next/zoom;
    zoom=next;
    render();
  }
  function mode(next) {
    tool=next;
    gesture=selection=stroke=lastTap=null;
    for (const btn of [pan,crop,draw]) btn.setAttribute("aria-pressed",String(btn===({pan,crop,draw})[tool]));
    options.hidden=tool==="pan";
    colours.hidden=width.hidden=tool!=="draw";
    apply.hidden=tool!=="crop";
    stage.dataset.tool=tool;
    update();
    render();
  }
  function update() {
    const b=edit.bounds;
    undo.disabled=!edit.edited;
    crop.disabled=draw.disabled=edit.full;
    apply.disabled=!selection || selection.w<2 || selection.h<2;
    use.disabled=download.disabled=busy || tool==="crop";
    if (local && !edit.edited) use.disabled=true;
    const size=b.w+" × "+b.h;
    info.textContent=tool==="crop" ? (apply.disabled ? "Drag across the picture to select a crop." :
      selection.w+" × "+selection.h+" · Apply or switch tools to cancel") :
      edit.full ? "Edit limit reached. Undo or save a copy." :
      tool==="draw" ? "Draw on the picture. Pinch with two fingers to zoom." :
      size+(edit.edited ? " · Edited copy" : " · Pinch or double-tap to zoom");
  }
  function render() {
    if (frame) cancelAnimationFrame(frame);
    frame=null;
    const w=stage.clientWidth,h=stage.clientHeight;
    if (!w || !h) return;
    const dpr=Math.min(devicePixelRatio || 1,2,4096/Math.max(w,h));
    if (canvas.width!==Math.round(w*dpr)) canvas.width=Math.round(w*dpr);
    if (canvas.height!==Math.round(h*dpr)) canvas.height=Math.round(h*dpr);
    ctx.setTransform(dpr,0,0,dpr,0,0);
    ctx.clearRect(0,0,w,h);
    const b=edit.bounds;
    scale=Math.min(w/b.w,h/b.h)*zoom;
    const dx=(b.w*scale-w)/2,dy=(b.h*scale-h)/2;
    x=clamp(x,-Math.max(0,dx),Math.max(0,dx));
    y=clamp(y,-Math.max(0,dy),Math.max(0,dy));
    left=x-dx;
    top=y-dy;
    ctx.drawImage(edit.bitmap,b.x,b.y,b.w,b.h,left,top,b.w*scale,b.h*scale);
    ctx.save();
    ctx.translate(left-b.x*scale,top-b.y*scale);
    ctx.scale(scale,scale);
    ctx.beginPath();
    ctx.rect(b.x,b.y,b.w,b.h);
    ctx.clip();
    if (selection) {
      const r=selection;
      ctx.rect(r.x,r.y,r.w,r.h);
      ctx.fillStyle="#050914ab";
      ctx.fill("evenodd");
      ctx.strokeStyle="#fff";
      ctx.lineWidth=2/scale;
      ctx.strokeRect(r.x,r.y,r.w,r.h);
    }
    if (stroke) {
      ctx.lineCap=ctx.lineJoin="round";
      ctx.lineWidth=stroke.size;
      ctx.strokeStyle=stroke.color;
      ctx.beginPath();
      for (const p of stroke.points) ctx.lineTo(p.x,p.y);
      ctx.stroke();
    }
    ctx.restore();
    zoomLabel.textContent=Math.round(zoom*100)+"%";
    minus.disabled=zoom===1;
    plus.disabled=zoom===12;
    Object.assign(stage.dataset,{zoom,x,y});
  }
  const repaint=()=>{frame??=requestAnimationFrame(render);};
  stage.onwheel=e=>{
    e.preventDefault();
    if (!gesture) zoomBy(Math.exp(-e.deltaY*(e.deltaMode ? .05 : .002)),point(e));
  };
  stage.onpointerdown=e=>{
    if (busy || e.button!==0 || fingers.size>=2) return;
    e.preventDefault();
    try { stage.setPointerCapture?.(e.pointerId); } catch {}
    const p=point(e);
    fingers.set(e.pointerId,p);
    if (fingers.size===2) {
      // A second finger always navigates, even with a pen tool selected.
      stroke=gesture=lastTap=null;
      repaint();
      return;
    }
    gesture={start:p,x,y,from:pixels(p),at:performance.now()};
    if (tool==="crop") { selection=null;update();repaint(); }
    if (tool==="draw" && !edit.full) {
      if (p.x<left || p.y<top || p.x>left+edit.bounds.w*scale || p.y>top+edit.bounds.h*scale) {
        gesture=null;
        return;
      }
      stroke={color,size:Number(width.value)/scale,points:[gesture.from]};
    }
  };
  function move(e) {
    if (!fingers.has(e.pointerId)) return;
    const p=point(e);
    const previous=fingers.get(e.pointerId);
    fingers.set(e.pointerId,p);
    if (fingers.size===2) {
      const other=Array.from(fingers.values()).find(q=>q!==p);
      const old=distance(previous,other);
      if (old>1) zoomBy(distance(p,other)/old,center(previous,other),center(p,other));
    } else if (gesture) {
      if (tool==="pan") {
        x=gesture.x+p.x-gesture.start.x;
        y=gesture.y+p.y-gesture.start.y;
      } else if (tool==="crop") {
        selection=rectangle(gesture.from,pixels(p));
        update();
      } else if (stroke && stroke.points.length<8192) {
        stroke.points.push(pixels(p));
      }
      repaint();
    }
  }
  stage.onpointermove=move;
  function release(e) {
    if (!fingers.delete(e.pointerId)) return;
    stroke=gesture=null;
    render();
  }
  stage.onpointercancel=stage.onlostpointercapture=release;
  stage.onpointerup=e=>{
    if (!fingers.has(e.pointerId)) return;
    move(e);
    if (stroke) {
      edit.add(stroke);
      if (edit.full) mode("pan");
      update();
    }
    if (gesture && tool==="pan") {
      const p=point(e);
      if (distance(gesture.start,p)<8 && performance.now()-gesture.at<350) {
        if (lastTap && performance.now()-lastTap.at<330 && distance(p,lastTap.start)<30) {
          zoom>1 ? fit() : zoomBy(2.5,p);
          lastTap=null;
        } else lastTap=gesture;
      } else lastTap=null;
    }
    release(e);
  };
  modal.addEventListener("keydown",e=>{
    if (e.target===width || e.ctrlKey || e.metaKey || e.altKey || gesture) return;
    switch(e.key) {
      case "+": case "=": zoomBy(1.5); break;
      case "-": zoomBy(1/1.5); break;
      case "0": fit();break;
      case "ArrowLeft": x+=40;break;
      case "ArrowRight": x-=40;break;
      case "ArrowUp": y+=40;break;
      case "ArrowDown": y-=40;break;
      default: return;
    }
    e.preventDefault();
    render();
  });

  async function save(toMessage) {
    if (busy || gesture || tool==="crop") return;
    busy=true;
    update();
    try {
      // Reuse the original object, including its exact bytes, unless edited.
      const file=edit.edited || !href ? await edit.file() : null;
      if (!modal.open || signal.aborted) return;
      if (toMessage) {
        const focus=attach({file,image:file ? "" : id});
        if (focus) {
          modal.close();
          focus.focus();
          focus.scrollIntoView({block:"nearest"});
        }
      } else {
        const a=node("a");
        a.href=file ? URL.createObjectURL(file) : href;
        a.download=file ? file.name : "picture-"+id.slice(-10);
        a.referrerPolicy="no-referrer";
        modal.append(a);
        a.click();
        a.remove();
        if (file) setTimeout(()=>URL.revokeObjectURL(a.href),60000);
      }
    } catch(error) {
      info.textContent=error.message || "Unable to save. Try again.";
    } finally {
      busy=false;
      download.disabled=use.disabled=false;
      if (local && !edit.edited) use.disabled=true;
    }
  }
  const size=new ResizeObserver(repaint);
  const dismiss=()=>modal.close();
  modal.onclose=()=>{
    signal.removeEventListener("abort",dismiss);
    size.disconnect();
    cancelAnimationFrame(frame);
    modal.remove();
    if (local) image.close();
  };
  signal.addEventListener("abort",dismiss,{once:true});
  modal.showModal();
  mode("pan");
  size.observe(stage);
  stage.focus({preventScroll:true});
}
