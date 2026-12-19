// A game URL stays on the current Launchpad origin. Keep app, room and variant
// routing intact. Feedback retains the ordinary discussion UI.
export function cabinetURL(game,origin){
  let url
  try{url=new URL(game.launch,origin)}catch{return null}
  if(url.origin!==origin||url.protocol!==new URL(origin).protocol||url.username||url.password||!url.pathname.startsWith('/try/'))return null
  if(game.id!=='irc'&&/^\/try\/(player|live|reach|haven|realms|flight|tables|crew|signal)\//.test(url.pathname))
    url.searchParams.set('cabinet','1')
  return url
}
export function cabinetView(api,dialog,frame,prefs){
  const header=dialog.querySelector('header'),exit=header.querySelector('#exit')
  const expand=document.createElement('button')
  expand.type='button'
  const fullscreen=()=>document.fullscreenElement===document.documentElement
  const original=fullscreen()
  let disposed=false,owned=false
  function update(){
    expand.hidden=!document.fullscreenEnabled||!!(document.fullscreenElement&&!fullscreen())
    expand.textContent=fullscreen()?'Window':'Full screen'
    expand.setAttribute('aria-label',fullscreen()?'Exit full screen':'Enter full screen')
  }
  function leave(){
    if(owned&&fullscreen())document.exitFullscreen().catch(()=>{})
    owned=false
  }
  async function enter(){
    try{
      await document.documentElement.requestFullscreen()
      owned=!original
      if(disposed)leave()
    }catch{} // Browser denied the request. The viewport layout is independent.
    update()
  }
  expand.onclick=()=>{
    if(fullscreen())document.exitFullscreen().catch(()=>{})
    else enter()
  }
  if(frame){
    frame.addEventListener('load',()=>{
      if(disposed)return
      try{
        const win=frame.contentWindow
        win.addEventListener('keydown',e=>{
          if(!disposed&&e.key==='Escape'&&!e.defaultPrevented&&!e.isComposing&&!document.fullscreenElement){
            e.preventDefault();api.close()
          }
        })
        if(document.activeElement===exit||document.activeElement===dialog||document.activeElement===document.body)win.focus()
      }catch{} // The return control remains available even if a frame navigates.
    },{once:true})
  }
  dialog.classList.add('game-view')
  dialog.classList.toggle('framed',!!frame)
  header.insertBefore(expand,exit)
  const oldLabel=exit.getAttribute('aria-label')
  exit.setAttribute('aria-label','Close game and return to hotel')
  document.addEventListener('fullscreenchange',update)
  update()
  api.onClose(()=>{
    disposed=true
    document.removeEventListener('fullscreenchange',update)
    expand.remove()
    dialog.classList.remove('game-view','framed')
    exit.setAttribute('aria-label',oldLabel)
    leave()
  })
  if(prefs.fullScreen&&!document.fullscreenElement&&document.fullscreenEnabled&&navigator.userActivation?.isActive)enter()
}
