// This module is bundled separately and deferred until the first hotel frame.
// Only the existing server-authorized trophy and catalog-validated server-verified
// achievement badges render. A sticker or client payload cannot choose its own
// artwork, title, score, proof or claimed rank.
import {STICKER_CATALOG,drawStickerEffect} from './avatars/bubbles.mjs'
import {ACHIEVEMENT_CATALOG,drawAchievementBadge,listVisibleAchievements,verifyAchievementClaim} from './avatars/achievements.mjs'
import {isPoolReference} from './avatars/sprites-25d.mjs'
import {THEME_PRESETS,PRESET_IDS,THEME_REQUIRED_FIELDS} from './themes/presets.mjs'
import {
  validateThemeManifest,createThemeRegistry,registerTheme,setActiveTheme,
  getActiveTheme,listThemes,subscribe,resolveTileOverride,resolveSpriteOverride,
  resolveAudioStem,resolveSfxOverride,resolveItemName,resolveSkyboxTint,
  resolveUiChrome,resolveAudioBridgeParams,isSafeColor,sanitizeThemeText,
} from './themes/theme-registry.mjs'
import {
  ROLES,DEFAULT_ROLE,NPC_COUNT_AT_LAUNCH,CAPABILITY_KEYS,ROLE_CAPABILITIES,
  isValidRole,getCapabilitiesForRole,hasCapability,assertCapability,
  getActiveNpcActors,createRoleRegistry,assignRole,revokeRole,isReservedServiceId,isNpcId,
} from './themes/roles.mjs'

export {
  THEME_PRESETS,PRESET_IDS,THEME_REQUIRED_FIELDS,
  validateThemeManifest,createThemeRegistry,registerTheme,setActiveTheme,
  getActiveTheme,listThemes,subscribe,resolveTileOverride,resolveSpriteOverride,
  resolveAudioStem,resolveSfxOverride,resolveItemName,resolveSkyboxTint,
  resolveUiChrome,resolveAudioBridgeParams,isSafeColor,sanitizeThemeText,
  ROLES,DEFAULT_ROLE,NPC_COUNT_AT_LAUNCH,CAPABILITY_KEYS,ROLE_CAPABILITIES,
  isValidRole,getCapabilitiesForRole,hasCapability,assertCapability,
  getActiveNpcActors,createRoleRegistry,assignRole,revokeRole,isReservedServiceId,isNpcId,
  ACHIEVEMENT_CATALOG,listVisibleAchievements,verifyAchievementClaim,drawAchievementBadge,
}

const byGlyph=new Map(Object.values(STICKER_CATALOG).filter(s=>s.id!=='trophy').map(s=>[s.glyph,s]))
const court={id:'rally_top_ten',title:'Court top ten',badgeGlyph:'🏆',badgeColor:'#ffcc58'}
export function chrome(skin){
  const key=Object.hasOwn(THEME_PRESETS,skin)?skin:(skin==='frost'?'winter_festival':skin==='parade'?'spring_parade':'default')
  return THEME_PRESETS[key].uiChrome
}

export function isValidBadge(badge){
  return Boolean(
    badge&&typeof badge.id==='string'&&Object.hasOwn(ACHIEVEMENT_CATALOG,badge.id)&&
    typeof badge.proofId==='string'&&badge.proofId.trim().length>0&&!isPoolReference(badge.proofId)
  )
}

export function drawMark(c,p,box,now,reducedMotion){
  const sticker=byGlyph.get(p.emote)
  const verifiedBadge=isValidBadge(p.badge)?ACHIEVEMENT_CATALOG[p.badge.id]:null
  if(!sticker&&p.emote!=='trophy'&&!verifiedBadge)return
  c.save()
  try{
    c.textBaseline='alphabetic'
    if(sticker)return drawStickerEffect(c,{...sticker,kind:'sticker',createdAt:0},
      {x:box.x,y:box.top+74},null,now,{reducedMotion})
    const activeAchievement=p.emote==='trophy'?court:{
      id:verifiedBadge.id,title:verifiedBadge.title,badgeGlyph:verifiedBadge.badgeGlyph,
      badgeColor:verifiedBadge.badgeColor,tier:verifiedBadge.tier,proofId:p.badge.proofId,
    }
    return drawAchievementBadge(c,{id:p.id,scaleClass:p.scaleClass,activeAchievement},box.x,box.top+66,
      {reducedMotion,timeMs:now,showTitle:true})
  }finally{c.restore()}
}
