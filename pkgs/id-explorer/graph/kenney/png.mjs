// The caller authenticates the exact file bytes before this decoder runs.
// Stream inflated rows. A 4096 x 2048 source must not allocate an intermediate
// full-colour image on a Worker just to return a small editing copy.
function requirePNG(ok){
  if(!ok)throw Object.assign(Error('Unsupported or damaged PNG'),{status:422});
}
const signature=[137,80,78,71,13,10,26,10];
export function pngInfo(bytes){
  requirePNG(bytes instanceof Uint8Array && bytes.length>=45 && bytes.length<=2097152 &&
    signature.every((b,i)=>bytes[i]===b));
  const view=new DataView(bytes.buffer,bytes.byteOffset,bytes.byteLength);
  const w=view.getUint32(16),h=view.getUint32(20);
  requirePNG(view.getUint32(8)===13 && view.getUint32(12)===0x49484452 &&
    w>0&&h>0&&w<=4096&&h<=4096&&w*h<=8388608);
  return {width:w,height:h};
}
function paeth(a,b,c){
  const p=a+b-c,x=Math.abs(p-a),y=Math.abs(p-b),z=Math.abs(p-c);
  return x<=y&&x<=z?a:y<=z?b:c;
}
const adam7=[[0,0,8,8],[4,0,8,8],[0,4,4,8],[2,0,4,4],[0,2,2,4],[1,0,2,2],[0,1,1,2]];
const depths={0:[1,2,4,8,16],2:[8,16],3:[1,2,4,8],4:[8,16],6:[8,16]};

export async function decodePNG(bytes,target){
  const {width:w,height:h}=pngInfo(bytes);
  const {width=w,height=h}=target??{};
  requirePNG(Number.isInteger(width)&&Number.isInteger(height)&&
    width>0&&height>0&&width<=w&&height<=h&&width*height<=600000);
  const depth=bytes[24],mode=bytes[25],interlace=bytes[28];
  requirePNG(depths[mode]?.includes(depth)&&bytes[26]===0&&bytes[27]===0&&interlace<2);
  const channels=[1,0,3,1,2,0,4][mode],bits=channels*depth,step=Math.ceil(bits/8);
  const view=new DataView(bytes.buffer,bytes.byteOffset,bytes.byteLength);
  const chunks=[];
  let palette,alpha,end=false;
  for(let offset=33;offset<=bytes.length-12&&!end;){
    const length=view.getUint32(offset),type=view.getUint32(offset+4);
    requirePNG(length<=bytes.length-offset-12);
    const chunk=bytes.subarray(offset+8,offset+8+length);
    if(type===0x504c5445)palette=chunk;
    if(type===0x74524e53)alpha=chunk;
    if(type===0x49444154)chunks.push(chunk);
    if(type===0x49454e44)end=true;
    offset+=length+12;
  }
  requirePNG(end&&chunks.length>0&&(mode!==3||(palette?.length>0&&palette.length%3===0)));
  const key=i=>alpha && alpha.length>i*2+1?(alpha[2*i]<<8)|alpha[2*i+1]:-1;
  const tr=key(0),tg=key(1),tb=key(2);
  const pixels=new Uint8Array(width*height*4);
  const xSamples=new Int32Array(w).fill(-1), ySamples=new Int32Array(h).fill(-1);
  for(let x=0;x<width;x++)xSamples[Math.floor((x+0.5)*w/width)]=x;
  for(let y=0;y<height;y++)ySamples[Math.floor((y+0.5)*h/height)]=y;
  const mask=(1<<depth)-1;
  function sample(row,n){
    if(depth===8)return row[n+1];
    if(depth===16)return row[n*2+1]*256+row[n*2+2];
    return (row[1+(n*depth>>3)]>>(8-depth-(n*depth%8)))&mask;
  }
  const u8=n=>depth===16?n>>8:depth===8?n:Math.round(n*255/mask);
  function rgba(row,x,at){
    const i=x*channels,r=sample(row,i);
    if(mode===3){
      requirePNG(3*r+2<palette.length);
      pixels[at]=palette[3*r];pixels[at+1]=palette[3*r+1];pixels[at+2]=palette[3*r+2];
      pixels[at+3]=alpha?.[r]??255;
    }else if(mode===0||mode===4){
      pixels[at]=pixels[at+1]=pixels[at+2]=u8(r);
      pixels[at+3]=mode===4?u8(sample(row,i+1)):r===tr?0:255;
    }else{
      const g=sample(row,i+1),b=sample(row,i+2);
      pixels[at]=u8(r);pixels[at+1]=u8(g);pixels[at+2]=u8(b);
      pixels[at+3]=mode===6?u8(sample(row,i+3)):r===tr&&g===tg&&b===tb?0:255;
    }
  }
  // Explicitly bound output bytes to the exact rows for this PNG.
  const reader=new Blob(chunks).stream().pipeThrough(new DecompressionStream('deflate')).getReader();
  let buf=new Uint8Array(0),pos=0;
  async function fill(row){
    for(let i=0;i<row.length;){
      if(pos===buf.length){
        const {value,done}=await reader.read();
        requirePNG(!done);
        buf=value;pos=0;
      }
      const n=Math.min(buf.length-pos,row.length-i);
      row.set(buf.subarray(pos,pos+n),i);
      i+=n;pos+=n;
    }
  }
  try{
    for(const [ox,oy,dx,dy] of interlace?adam7:[[0,0,1,1]]){
      if(ox>=w||oy>=h)continue;
      const count=Math.ceil((w-ox)/dx),size=1+Math.ceil(count*bits/8);
      let row=new Uint8Array(size),prev=new Uint8Array(size);
      for(let sy=oy;sy<h;sy+=dy){
        await fill(row);
        const filter=row[0];
        requirePNG(filter<=4);
        if(filter)for(let j=1;j<size;j++){
          const a=j>step?row[j-step]:0,b=prev[j],c=j>step?prev[j-step]:0;
          row[j]+=filter===1?a:filter===2?b:filter===3?(a+b)>>1:paeth(a,b,c);
        }
        const y=ySamples[sy];
        if(y>=0)for(let k=0;k<count;k++){
          const x=xSamples[ox+k*dx];
          if(x>=0)rgba(row,k,4*(y*width+x));
        }
        [row,prev]=[prev,row];
      }
    }
    requirePNG(pos===buf.length&&(await reader.read()).done);
  }finally{await reader.cancel().catch(()=>{});}
  return {width,height,pixels};
}
