const byId = id => document.getElementById(id);
function tick() {
  const now=new Date();
  byId('day').textContent=now.toLocaleDateString('en-US',{weekday:'long',month:'long',day:'numeric'});
  byId('time').textContent=now.toTimeString().slice(0,5);
  setTimeout(tick,60000-now.getSeconds()*1000-now.getMilliseconds());
}
tick();
const scenes=[...document.querySelectorAll('.thumbs button')];
let active=0;
async function choose(idx) {
  const k=active=(idx+scenes.length)%scenes.length;
  const name=scenes[k].dataset.name;
  const picture=new Image();
  picture.src='img/'+name.toLowerCase()+'.webp';
  try {await picture.decode();} catch {return;}
  if(k!==active)return;
  byId('scene').src=picture.src;
  byId('art').dataset.theme=name;
  byId('label').textContent=name;
  byId('count').textContent='0'+(k+1)+' / 0'+scenes.length;
  scenes.forEach((button,i)=>button.setAttribute('aria-pressed',String(i===k)));
  if(!matchMedia('(prefers-reduced-motion: reduce)').matches)
    byId('art').animate([{opacity:.55,transform:'scale(1.025)'},{opacity:1,transform:'scale(1)'}],{duration:450,easing:'ease-out'});
}
scenes.forEach((button,i)=>button.onclick=()=>choose(i));
byId('prev').onclick=()=>choose(active-1);
byId('next').onclick=()=>choose(active+1);
const guide=byId('guide');
document.addEventListener('keydown',e=>{
  if(!guide.open && ['ArrowLeft','ArrowRight'].includes(e.key))choose(active+(e.key==='ArrowLeft'?-1:1));
});
byId('help').onclick=()=>guide.showModal();
byId('close').onclick=()=>guide.close();
guide.onclick=e=>{if(e.target===guide && !guide.matches(':hover'))guide.close()};
