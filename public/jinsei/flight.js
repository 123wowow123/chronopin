const $=s=>document.querySelector(s), c=$('canvas'), g=c.getContext('2d')
let w,h,mode='home',held=false,y,v,time,points,lights,ctx,sound=true,best=0
try{best=Number(localStorage.jinsei)||0}catch{}
function resize(){
 w=innerWidth;h=innerHeight
 const d=Math.min(devicePixelRatio,3)
 c.width=w*d;c.height=h*d;g.setTransform(d,0,0,d,0,0)
}
onresize=resize;resize()
function note(i){
 if(!sound||!window.AudioContext)return
 ctx??=new AudioContext()
 ctx.resume()
 const osc=ctx.createOscillator(),vol=ctx.createGain(),t=ctx.currentTime
 osc.frequency.value=[392,440,523,587,659,784][i%6]
 vol.gain.setValueAtTime(.001,t);vol.gain.exponentialRampToValueAtTime(.13,t+.015)
 vol.gain.exponentialRampToValueAtTime(.001,t+.85)
 osc.connect(vol).connect(ctx.destination);osc.start();osc.stop(t+.9)
}
function show(m){
 mode=m;held=false
 $('#best').textContent='Best  '+best+' / 30'
 $('#home').hidden=m!='home';$('#hud').hidden=m!='fly'
 $('#panel').hidden=m=='fly'||m=='home';$('#tip').hidden=m!='fly'
}
function dialog(m,title,copy,label,fn){
 show(m);$('h2').textContent=title;$('p').textContent=copy
 $('#action').textContent=label;$('#action').onclick=fn
}
function start(){
 note(0);points=time=v=0;y=.5
 lights=Array.from({length:30},(_,i)=>({t:2.6+i*.93,y:.5+.25*Math.sin(i*.73),hit:false}))
 show('fly')
}
function pause(){
 if(mode=='fly')dialog('pause','Flight paused',points+' of 30 lights collected','Resume',()=>show('fly'))
}
$('#start').onclick=start
$('#pause').onclick=pause
$('#help').onclick=()=>dialog('help','How to fly','Hold anywhere or press Space to climb. Release to glide down. Fly through as many of the 30 golden lights as you can.','Begin Flight',start)
$('#back').onclick=()=>show('home')
$('#audio').onclick=()=>{
 sound=!sound;$('#audio').setAttribute('aria-pressed',sound)
 $('#waves').setAttribute('d',sound?'M16 8Q20 12 16 16M19 5Q26 12 19 19':'M16 9L22 15M16 15L22 9')
 note(2)
}
onpointerdown=e=>{if(mode=='fly'&&!e.target.closest('button'))held=true}
onpointerup=onpointercancel=()=>held=false
onkeydown=e=>{
 if(e.code=='Space'&&mode=='fly'){e.preventDefault();held=true}
 if(e.key=='Escape')pause()
}
onkeyup=e=>{if(e.code=='Space')held=false}
onblur=pause;document.onvisibilitychange=()=>{if(document.hidden)pause()}
function plane(x,z,size,angle){
 g.save();g.translate(x,z);g.rotate(angle);g.scale(size/100,size/100)
 function fold(color,...p){
  g.beginPath();g.moveTo(...p[0]);for(let a of p.slice(1))g.lineTo(...a)
  g.closePath();g.fillStyle=color;g.fill()
 }
 fold('#ff764b',[-53,-19],[55,-12],[-24,2])
 fold('#922d23',[-24,2],[55,-12],[-18,27])
 fold('#c33e29',[-18,27],[-9,10],[55,-12])
 fold('#eb492c',[-14,6],[55,-12],[5,24])
 fold('#ffbd88',[-14,6],[55,-12],[-11,7])
 g.restore()
}
function fly(dt){
 if(mode=='fly'){
 time+=dt;v+=((held?-.43:.32)-v)*(1-Math.exp(-6*dt))
 y=Math.max(.12,Math.min(.9,y+v*dt))
 $('#tip').hidden=time>4
 }
 const x=w*.23,s=Math.min(90,Math.max(48,h*.1))
 for(let a of lights){
  let dx=(a.t-time)*w*.39,z=a.y*h
  if(a.hit||dx< -x-30||dx>w)continue
  if(mode==="fly"&&Math.abs(dx)<s*.48&&Math.abs(z-y*h)<Math.max(32,h*.06)){
   a.hit=true;note(++points);continue
  }
  g.save();g.translate(x+dx,z);g.shadowColor='#ff9800';g.shadowBlur=12
  g.fillStyle='#fff69c';g.strokeStyle='#d78014';g.lineWidth=2
  g.beginPath()
  for(let j=0;j<8;j++){
   let r=j%2?6:16;g.lineTo(Math.cos(j*Math.PI/4)*r,Math.sin(j*Math.PI/4)*r)
  }
  g.closePath();g.fill();g.stroke();g.restore()
 }
 plane(x,y*h,s,v)
 $('#score').textContent='✦  '+points+' / 30'
 if(time>30.8&&mode=='fly'){
  let record=points>best;best=Math.max(best,points)
  try{localStorage.jinsei=best}catch{}
  dialog('end',record?'New best!':'Flight complete',points+' of 30 lights collected','Fly Again',start)
 }
}
let last=0
function frame(ms){
 let t=ms/1000,dt=Math.min(.05,t-last);last=t
 g.clearRect(0,0,w,h)
 for(let i=1;i<=23;i++){
  g.save();g.translate(w*((i*.618+t*.023)%1)+16*Math.sin(t+i),h*((i*.327+t*.045)%1))
  g.rotate(t+i);g.fillStyle='#f27462aa';g.beginPath();g.ellipse(0,0,3+i%5,2+i%2,0,0,7);g.fill();g.restore()
 }
 if(mode=='home'||mode=='help'){
  const s=Math.min(w*.26,h*.17),z=h*.516+Math.sin(t*1.6)*5
  g.save();g.translate(w/2,z);g.scale(s/100,s/100)
  g.strokeStyle='#8c503b99';g.setLineDash([3,5]);g.lineWidth=1.2
  g.stroke(new Path2D('M-39 7 C-155 70 -105 -38 -80 0 S-175 60 -240 32'));g.restore()
  plane(w/2,z,s,-.17+.045*Math.sin(t*1.6))
 }else fly(dt)
 requestAnimationFrame(frame)
}
show('home');requestAnimationFrame(frame)

// Keep the seal in the title so the page and the game share the same scenery.
const seal = $('#seal')
let resetSeal
function setGameOpen(open) {
  show('home')
  seal.hidden = $('#intro').hidden = open
  $('#start').hidden = $('footer').hidden = $('#exit').hidden = !open
  $('small').textContent = open ? 'PAPER FLIGHT' : 'A GAME FOR IPHONE'
  if (open) {
    note(4)
    $('#start').focus()
  } else {
    seal.focus()
  }
}
seal.onclick = () => {
  clearTimeout(resetSeal)
  const count = Number(seal.dataset.count || 0) + 1
  if (count === 3) {
    delete seal.dataset.count
    setGameOpen(true)
    return
  }
  seal.dataset.count = count
  resetSeal = setTimeout(() => delete seal.dataset.count, 2000)
}
$('#exit').onclick = () => setGameOpen(false)
