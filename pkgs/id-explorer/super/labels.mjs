// Canvas labels are laid out in world pixels. Keep long words readable on a
// small phone and allow neighbours to speak at the same time.
export function wrapBubble(message,measure,width,limit=4){
  const lines=[]
  let row=''
  for(const word of message.trim().split(/\s+/u)){
    const joined=row?row+' '+word:word
    if(measure(joined)<=width){row=joined;continue}
    if(row)lines.push(row)
    row=''
    for(const ch of word){
      if(row&&measure(row+ch)>width){lines.push(row);row=''}
      row+=ch
    }
  }
  if(row)lines.push(row)
  if(lines.length>limit){
    const chars=Array.from(lines[limit-1])
    while(chars.length&&measure(chars.join('')+'…')>width)chars.pop()
    return [...lines.slice(0,limit-1),chars.join('')+'…']
  }
  return lines
}
export function placeLabel(x,bottom,w,h,view,placed){
  x=Math.max(view.left+w/2,Math.min(view.right-w/2,x))
  const left=x-w/2,right=left+w
  // Only bubbles that share a column with this one can push it, so find
  // those once. A crowd of 960 then costs one pass over the placed list plus
  // the rises inside this column, not a full rescan on every rise.
  const column=[]
  for(const box of placed)if(right+4>box.left&&left<box.right+4)column.push(box)
  // Rise above touching neighbours. Never put a bubble underneath a name.
  // Each rise clears at least one box for good, so this ends within
  // column.length + 1 passes.
  for(;;){
    if(bottom-h<view.top||bottom>view.bottom)return null
    let next=bottom
    for(const box of column)if(bottom+3>box.top&&bottom-h<box.bottom+3)next=Math.min(next,box.top-4)
    if(next===bottom){
      const box={x,left,right,top:bottom-h,bottom}
      placed.push(box)
      return box
    }
    bottom=next
  }
}
