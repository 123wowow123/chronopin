let pending = false, sequence = 0
export async function leaderboard(controls){
 if (!controls && (pending || document.hidden || document.querySelector('#home').hidden)) return
 const board = document.querySelector('#board')
 const list = document.querySelector('#leaders')
 const id = ++sequence
 pending = !!controls
 try {
  const response = await fetch('/api/jinsei', controls ? {
   method:'POST', headers:{'Content-Type':'application/json'},
   body:JSON.stringify({controls}), keepalive:true
  } : {cache:'no-store'})
  if (!response.ok) throw Error()
  const {leaders} = await response.json()
  if(id !== sequence) return
  list.replaceChildren()
  for(const [i, entry] of leaders.slice(0,3).entries()){
   const item = document.createElement('li')
   const name = document.createElement('span')
   const score = document.createElement('strong')
   name.textContent = entry.userName ? '@'+entry.userName : 'Anonymous'
   name.title = name.textContent
   score.textContent = entry.score+' / 30'
   item.append(String(i+1),name,score)
   list.append(item)
  }
  board.hidden = !list.childElementCount
 } catch {
  if(id === sequence) board.hidden = true
 } finally {
  if(id === sequence) pending = false
 }
}
setInterval(()=>leaderboard(), 30000)
window.addEventListener('focus',()=>leaderboard())
