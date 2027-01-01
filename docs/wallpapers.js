(() => {
'use strict';
const $ = s => document.querySelector(s);
const $$ = s => [...document.querySelectorAll(s)];
const reduced = matchMedia('(prefers-reduced-motion: reduce)').matches;
const finePointer = matchMedia('(pointer: fine)').matches;

const cards = $$('.card');
const data = cards.map(card => ({
  name: card.dataset.name, desc: card.dataset.desc, alt: card.dataset.alt,
  full: card.dataset.full, raw: card.dataset.raw, cat: card.dataset.cat, el: card
}));

/* live depth clock */
const dayEl = $('#clock-day'), timeEl = $('#clock-time'), secEl = $('#clock-sec');
function tickClock() {
  const now = new Date();
  const h = String(now.getHours()).padStart(2, '0');
  const m = String(now.getMinutes()).padStart(2, '0');
  const s = String(now.getSeconds()).padStart(2, '0');
  dayEl.textContent = now.toLocaleDateString('en-US', { weekday: 'long', month: 'long', day: 'numeric' });
  timeEl.textContent = h + ':' + m;
  timeEl.setAttribute('datetime', h + ':' + m);
  secEl.textContent = s;
  setTimeout(tickClock, Math.max(50, 1000 - now.getMilliseconds()));
}
tickClock();

/* hero showcase */
const stage = $('#stage-card'), slidesEl = $('#stage-slides'), dotsEl = $('#stage-dots');
const stageName = $('#stage-name'), stageDesc = $('#stage-desc');
let stageIndex = 0, stageTimer = null, stagePaused = false;
const slides = data.map((w, i) => {
  const img = new Image();
  img.src = w.full;
  img.alt = w.alt;
  img.decoding = 'async';
  img.loading = i === 0 ? 'eager' : 'lazy';
  slidesEl.appendChild(img);
  const dot = document.createElement('button');
  dot.type = 'button';
  dot.setAttribute('role', 'tab');
  dot.setAttribute('aria-label', 'Show ' + w.name);
  dot.addEventListener('click', e => { e.stopPropagation(); showStage(i); restartStage(); });
  dotsEl.appendChild(dot);
  return { img, dot };
});
function showStage(i, immediate) {
  stageIndex = (i + data.length) % data.length;
  slides.forEach((s, k) => {
    const on = k === stageIndex;
    if (on) {
      s.img.classList.remove('on');
      if (!immediate) void s.img.offsetWidth;
      s.img.classList.add('on');
    } else s.img.classList.remove('on');
    s.dot.setAttribute('aria-selected', String(on));
  });
  stageName.textContent = data[stageIndex].name;
  stageDesc.textContent = data[stageIndex].desc;
}
function startStage() {
  if (stageTimer) clearInterval(stageTimer);
  if (reduced) return;
  stageTimer = setInterval(() => {
    if (!stagePaused && !document.hidden && !box.open) showStage(stageIndex + 1);
  }, 4500);
}
function restartStage() { startStage(); }
stage.addEventListener('pointerenter', () => { stagePaused = true; });
stage.addEventListener('pointerleave', () => { stagePaused = false; });
stage.addEventListener('focusin', () => { stagePaused = true; });
stage.addEventListener('focusout', () => { stagePaused = false; });
showStage(0, true);
startStage();

/* starfield */
const canvas = $('#stars'), ctx = canvas.getContext('2d');
let stars = [], shooting = null, W = 0, H = 0, lastShot = 0;
function sizeStars() {
  const dpr = Math.min(devicePixelRatio || 1, 2);
  W = innerWidth; H = innerHeight;
  canvas.width = Math.round(W * dpr); canvas.height = Math.round(H * dpr);
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  const count = Math.max(45, Math.min(170, Math.round(W * H / 16000)));
  stars = Array.from({ length: count }, () => ({
    x: Math.random() * W, y: Math.random() * H,
    r: Math.random() * 1.3 + 0.25,
    a: Math.random() * 0.5 + 0.15,
    p: Math.random() * Math.PI * 2,
    s: Math.random() * 1.4 + 0.4,
    vx: -(Math.random() * 0.05 + 0.01),
    vy: Math.random() * 0.06 + 0.015
  }));
  if (reduced) drawStars(0);
}
function drawStars(t) {
  ctx.clearRect(0, 0, W, H);
  for (const st of stars) {
    ctx.globalAlpha = reduced ? st.a : st.a * (0.62 + 0.38 * Math.sin(t * 0.001 * st.s + st.p));
    ctx.fillStyle = st.r > 1.1 ? '#cfe0ff' : '#ffffff';
    ctx.beginPath(); ctx.arc(st.x, st.y, st.r, 0, 6.2832); ctx.fill();
    if (!reduced) {
      st.x += st.vx; st.y += st.vy;
      if (st.y > H + 2) { st.y = -2; st.x = Math.random() * W; }
      if (st.x < -2) st.x = W + 2;
    }
  }
  ctx.globalAlpha = 1;
  if (!reduced) {
    if (!shooting && t - lastShot > 5200 && Math.random() < 0.03) {
      shooting = { x: W * (0.25 + Math.random() * 0.65), y: H * Math.random() * 0.35,
        vx: -(6 + Math.random() * 4), vy: 3 + Math.random() * 2, life: 1 };
      lastShot = t;
    }
    if (shooting) {
      shooting.x += shooting.vx; shooting.y += shooting.vy; shooting.life -= 0.022;
      const g = ctx.createLinearGradient(shooting.x, shooting.y, shooting.x - shooting.vx * 12, shooting.y - shooting.vy * 12);
      g.addColorStop(0, 'rgba(255,255,255,' + Math.max(0, shooting.life).toFixed(3) + ')');
      g.addColorStop(1, 'rgba(255,255,255,0)');
      ctx.strokeStyle = g; ctx.lineWidth = 1.6;
      ctx.beginPath(); ctx.moveTo(shooting.x, shooting.y);
      ctx.lineTo(shooting.x - shooting.vx * 12, shooting.y - shooting.vy * 12); ctx.stroke();
      if (shooting.life <= 0 || shooting.y > H + 20 || shooting.x < -60) shooting = null;
    }
  }
}
sizeStars();
if (!reduced) requestAnimationFrame(function starLoop(t) { drawStars(t); requestAnimationFrame(starLoop); });
addEventListener('resize', sizeStars);

/* pointer spotlight */
const spot = $('#spot');
let spotQueued = false, pmx = '50%', pmy = '18%';
if (finePointer && !reduced) {
  addEventListener('pointermove', e => {
    pmx = (e.clientX / innerWidth * 100).toFixed(2) + '%';
    pmy = (e.clientY / innerHeight * 100).toFixed(2) + '%';
    if (!spotQueued) {
      spotQueued = true;
      requestAnimationFrame(() => {
        spot.style.setProperty('--mx', pmx);
        spot.style.setProperty('--my', pmy);
        spotQueued = false;
      });
    }
  }, { passive: true });
}

/* scroll progress, sticky header, back to top */
const sbar = $('#sbar'), header = $('header'), totop = $('#totop');
let scrollQueued = false;
function onScroll() {
  const doc = document.documentElement;
  const max = doc.scrollHeight - innerHeight;
  const p = max > 0 ? Math.min(1, Math.max(0, scrollY / max)) : 0;
  sbar.style.transform = 'scaleX(' + p.toFixed(4) + ')';
  header.classList.toggle('scrolled', scrollY > 24);
  totop.classList.toggle('show', scrollY > 640);
  scrollQueued = false;
}
addEventListener('scroll', () => {
  if (!scrollQueued) { scrollQueued = true; requestAnimationFrame(onScroll); }
}, { passive: true });
onScroll();
totop.addEventListener('click', () => scrollTo({ top: 0, behavior: reduced ? 'auto' : 'smooth' }));

/* reveal on scroll */
const revealEls = [...$$('.reveal'), ...cards];
cards.forEach((c, i) => c.style.setProperty('--d', ((i % 4) * 70) + 'ms'));
if (!reduced && 'IntersectionObserver' in window) {
  const io = new IntersectionObserver(entries => {
    entries.forEach(en => {
      if (en.isIntersecting) { en.target.classList.add('in'); io.unobserve(en.target); }
    });
  }, { threshold: 0.08, rootMargin: '0px 0px -6% 0px' });
  revealEls.forEach(el => io.observe(el));
} else {
  revealEls.forEach(el => el.classList.add('in'));
}

/* animated counters */
const counters = $$('.stat strong[data-count]');
function runCounter(el) {
  const target = +el.dataset.count;
  if (reduced) { el.textContent = target; return; }
  const dur = 1200, t0 = performance.now();
  requestAnimationFrame(function step(now) {
    const p = Math.min(1, (now - t0) / dur);
    el.textContent = Math.round(target * (1 - Math.pow(1 - p, 3)));
    if (p < 1) requestAnimationFrame(step);
  });
}
if (!reduced && 'IntersectionObserver' in window) {
  const cio = new IntersectionObserver(entries => {
    entries.forEach(en => {
      if (en.isIntersecting) { runCounter(en.target); cio.unobserve(en.target); }
    });
  }, { threshold: 0.4 });
  counters.forEach(el => { el.textContent = '0'; cio.observe(el); });
} else {
  counters.forEach(el => { el.textContent = el.dataset.count; });
}

/* 3D tilt */
function addTilt(el, max) {
  if (!finePointer || reduced) return;
  let raf = 0, rx = 0, ry = 0;
  el.addEventListener('pointermove', e => {
    const r = el.getBoundingClientRect();
    ry = ((e.clientX - r.left) / r.width - 0.5) * 2;
    rx = ((e.clientY - r.top) / r.height - 0.5) * -2;
    if (!raf) raf = requestAnimationFrame(() => {
      el.style.setProperty('--ry', (ry * max).toFixed(2) + 'deg');
      el.style.setProperty('--rx', (rx * max).toFixed(2) + 'deg');
      raf = 0;
    });
  });
  el.addEventListener('pointerleave', () => {
    if (raf) { cancelAnimationFrame(raf); raf = 0; }
    el.style.setProperty('--ry', '0deg');
    el.style.setProperty('--rx', '0deg');
  });
}
addTilt(stage, 4.5);
cards.forEach(c => addTilt(c, 5));

/* filtering */
const chips = $$('.chip');
const gridCount = $('#grid-count');
let activeFilter = 'all';
function lbList() { return data.filter(w => activeFilter === 'all' || w.cat === activeFilter); }
function applyFilter(filter) {
  activeFilter = filter;
  chips.forEach(ch => {
    const on = ch.dataset.filter === filter;
    ch.classList.toggle('on', on);
    ch.setAttribute('aria-pressed', String(on));
  });
  let shown = 0;
  cards.forEach((card, i) => {
    const match = filter === 'all' || data[i].cat === filter;
    card.classList.toggle('hide', !match);
    if (match) {
      card.style.setProperty('--d', (shown * 55) + 'ms');
      if (!reduced) {
        card.classList.remove('in');
        requestAnimationFrame(() => requestAnimationFrame(() => card.classList.add('in')));
      } else {
        card.classList.add('in');
      }
      shown++;
    }
  });
  gridCount.textContent = 'Showing ' + shown + ' of ' + cards.length;
}
chips.forEach(ch => ch.addEventListener('click', () => applyFilter(ch.dataset.filter)));

/* lightbox and slideshow */
const box = $('#lightbox'), lbImg = $('#lb-img'), lbName = $('#lb-name'), lbDesc = $('#lb-desc');
const lbDl = $('#lb-dl'), lbCount = $('#lb-count'), lbPlay = $('#lb-play'), lbBar = $('#lb-progress');
const SLIDE_MS = 4500;
let lbCard = 0, playing = false, playTimer = null, lbSwapTimer = 0;

function startProgress() {
  if (reduced) { lbBar.style.animation = 'none'; lbBar.style.width = '100%'; return; }
  lbBar.style.animation = 'none';
  void lbBar.offsetWidth;
  lbBar.style.animation = 'lbprog ' + SLIDE_MS + 'ms linear forwards';
}
function stopProgress() {
  lbBar.style.animation = 'none';
  lbBar.style.width = '0';
}
function setPlaying(on) {
  playing = on;
  box.classList.toggle('playing', on);
  lbPlay.setAttribute('aria-pressed', String(on));
  lbPlay.textContent = on ? 'Pause' : 'Play';
  if (playTimer) { clearInterval(playTimer); playTimer = null; }
  if (on) {
    lbBar.style.width = '';
    startProgress();
    playTimer = setInterval(() => lbStep(1), SLIDE_MS);
  } else {
    lbBar.style.width = '';
    stopProgress();
  }
}
function renderLb(cardIndex) {
  const list = lbList();
  if (!list.length) return;
  let pos = list.findIndex(w => w.el === cards[cardIndex]);
  if (pos < 0) pos = 0;
  const w = list[pos];
  lbCard = cards.indexOf(w.el);
  lbName.textContent = w.name;
  lbDesc.textContent = w.desc;
  lbDl.href = w.raw;
  lbCount.textContent = String(pos + 1).padStart(2, '0') + ' / ' + String(list.length).padStart(2, '0');
  const swap = () => {
    lbImg.src = w.full;
    lbImg.alt = w.alt;
    if (lbImg.complete) lbImg.classList.remove('swap');
  };
  clearTimeout(lbSwapTimer);
  if (reduced) swap();
  else {
    lbImg.classList.add('swap');
    lbSwapTimer = setTimeout(swap, 150);
  }
  if (playing) startProgress();
}
lbImg.addEventListener('load', () => lbImg.classList.remove('swap'));
function lbStep(dir) {
  const list = lbList();
  if (!list.length) return;
  let pos = list.findIndex(w => w.el === cards[lbCard]);
  if (pos < 0) pos = 0;
  pos = (pos + dir + list.length) % list.length;
  renderLb(cards.indexOf(list[pos].el));
}
function openLightbox(cardIndex, autoplay) {
  renderLb(cardIndex);
  if (!box.open) box.showModal();
  if (autoplay) setPlaying(true);
  else if (!playing) stopProgress();
}
cards.forEach((card, i) => {
  card.querySelector('.shot').addEventListener('click', () => openLightbox(i));
});
$('#stage-open').addEventListener('click', e => {
  e.stopPropagation();
  openLightbox(cards.indexOf(data[stageIndex].el));
});
stage.addEventListener('click', e => {
  if (e.target.closest('button')) return;
  openLightbox(cards.indexOf(data[stageIndex].el));
});
$('#random-btn').addEventListener('click', () => {
  const list = lbList();
  if (!list.length) return;
  const pick = list[Math.floor(Math.random() * list.length)];
  openLightbox(cards.indexOf(pick.el));
});
$('#play-btn').addEventListener('click', () => {
  const list = lbList();
  if (!list.length) return;
  openLightbox(cards.indexOf(list[0].el), true);
});
$('#lb-close').addEventListener('click', () => box.close());
$('#lb-prev').addEventListener('click', () => lbStep(-1));
$('#lb-next').addEventListener('click', () => lbStep(1));
lbPlay.addEventListener('click', () => setPlaying(!playing));
box.addEventListener('click', e => { if (e.target === box) box.close(); });
box.addEventListener('close', () => {
  setPlaying(false);
  clearTimeout(lbSwapTimer);
  lbImg.classList.remove('swap');
});
document.addEventListener('keydown', e => {
  if (!box.open) return;
  if (e.key === 'ArrowLeft') { e.preventDefault(); lbStep(-1); }
  else if (e.key === 'ArrowRight') { e.preventDefault(); lbStep(1); }
});
let touchX = 0, touchY = 0;
const frame = lbImg.parentElement;
frame.addEventListener('touchstart', e => {
  const t = e.changedTouches[0]; touchX = t.clientX; touchY = t.clientY;
}, { passive: true });
frame.addEventListener('touchend', e => {
  const t = e.changedTouches[0];
  const dx = t.clientX - touchX, dy = t.clientY - touchY;
  if (Math.abs(dx) > 44 && Math.abs(dx) > Math.abs(dy) * 1.4) lbStep(dx < 0 ? 1 : -1);
}, { passive: true });
})();
