const cards=[...document.querySelectorAll('.card')];
const box=document.getElementById('lightbox');
const img=document.getElementById('lb-img');
const nameEl=document.getElementById('lb-name');
const descEl=document.getElementById('lb-desc');
const dlEl=document.getElementById('lb-dl');
let current=0;
function show(i) {
  current=(i+cards.length)%cards.length;
  const card=cards[current];
  img.src=card.dataset.full;
  img.alt=card.dataset.alt||card.dataset.name;
  nameEl.textContent=card.dataset.name;
  descEl.textContent=card.dataset.desc;
  dlEl.href=card.dataset.raw;
  if(!box.open) box.showModal();
}
cards.forEach((card,i)=>{
  card.querySelector('.shot').onclick=()=>show(i);
});
document.getElementById('lb-close').onclick=()=>box.close();
document.getElementById('lb-prev').onclick=()=>show(current-1);
document.getElementById('lb-next').onclick=()=>show(current+1);
box.addEventListener('click',e=>{if(e.target===box)box.close()});
document.addEventListener('keydown',e=>{
  if(!box.open)return;
  if(e.key==='ArrowLeft'){e.preventDefault();show(current-1)}
  if(e.key==='ArrowRight'){e.preventDefault();show(current+1)}
});
