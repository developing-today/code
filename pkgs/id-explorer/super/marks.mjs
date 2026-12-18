// This module is bundled separately and deferred until the first hotel frame.
// Only the existing server-authorized trophy gets a badge. A sticker cannot
// choose its own artwork, title, score, proof or claimed rank.
import {STICKER_CATALOG,drawStickerEffect} from './avatars/bubbles.mjs'
import {drawAchievementBadge} from './avatars/achievements.mjs'
import {THEME_PRESETS} from './themes/presets.mjs'

const byGlyph=new Map(Object.values(STICKER_CATALOG).filter(s=>s.id!=='trophy').map(s=>[s.glyph,s]))
const court={id:'rally_top_ten',title:'Court top ten',badgeGlyph:'🏆',badgeColor:'#ffcc58'}
export function chrome(skin){
  const key=skin==='frost'?'winter_festival':skin==='parade'?'spring_parade':'default'
  return THEME_PRESETS[key].uiChrome
}

export function drawMark(c,p,box,now,reducedMotion){
  const sticker=byGlyph.get(p.emote)
  if(!sticker&&p.emote!=='trophy')return
  c.save()
  try{
    c.textBaseline='alphabetic'
    if(sticker)return drawStickerEffect(c,{...sticker,kind:'sticker',createdAt:0},
      {x:box.x,y:box.top+74},null,now,{reducedMotion})
    return drawAchievementBadge(c,{id:p.id,activeAchievement:court},box.x,box.top+66,
      {reducedMotion,timeMs:now,showTitle:true})
  }finally{c.restore()}
}
