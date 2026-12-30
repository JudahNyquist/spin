'use strict';
const $ = s => document.querySelector(s);
const all = s => [...document.querySelectorAll(s)];
const body = document.body;
const host = window.chrome?.webview;
const engine = !!window.wallpaperRegisterMediaPropertiesListener;
const defaults = {scene:0,lyrics:'wall',background:true};
let config={...defaults}, track={}, clock={playing:false,position:0,duration:0}, received=0;
let wall=false, resting=false, lines=[], scrubbing=false, albums=false, cleared=false;
let noticeTimer, clearTimer, tickTimer, full=false, written='', writing=Promise.resolve();

function notice(text) {
  $('#notice').textContent=text;
  $('#notice').hidden=false;
  clearTimeout(noticeTimer);
  noticeTimer=setTimeout(()=>$('#notice').hidden=true,3400);
}
function button(name,action) {
  const el=document.createElement('button');
  el.textContent=name;
  el.onclick=action;
  return el;
}
function active(el,value) {
  el.classList.toggle('active',!!value);
  el.setAttribute('aria-pressed',!!value);
}
function fitTitle() {
  const title=$('#song');
  title.style.fontSize='';
  if(title.scrollWidth>title.clientWidth) {
    const natural=parseFloat(getComputedStyle(title).fontSize);
    title.style.fontSize=Math.max(natural*.55,natural*title.clientWidth/title.scrollWidth-1)+'px';
  }
}
window.addEventListener('resize',fitTitle);
function settings(data) {
  const refresh=!!config.automatic!==!!data.config.automatic ||
    (config.lyrics==='off')!==(data.config.lyrics==='off');
  config=data.config;
  wall=!!data.wall;
  body.dataset.scene=config.scene;
  $('#deck>img').src=config.scene===2?'overhead.png':'player.png';
  body.dataset.lyrics=config.lyrics;
  body.classList.toggle('wall',wall);
  body.classList.toggle('paper',!config.background);
  all('nav button').forEach(b=>active(b,Number(b.dataset.scene)===config.scene));
  all('[data-mode]').forEach(b=>active(b,b.dataset.mode===config.lyrics));
  all('[data-toggle]').forEach(b=>{
    const k=b.dataset.toggle;
    active(b,k==='background'?!config.background:k==='startup'?data.startup:config[k]);
  });
  const every=button('All displays',()=>send('all'));
  active(every,config.all);
  $('#monitors').replaceChildren(every,...(data.monitors||[]).map((s,i)=>{
    const el=button(s.label,()=>send('screen:'+i));
    active(el,s.active);
    return el;
  }));
  fitTitle();
  if(refresh && track.title) loadWords();
  rest();
}
function send(cmd) {
  if (host) return host.postMessage(cmd);
  if (cmd.startsWith('scene:')) config.scene=Number(cmd.slice(6));
  else if (cmd.startsWith('lyrics:')) config.lyrics=cmd.slice(7);
  else if (cmd==='fullscreen') {
    if(document.fullscreenElement) document.exitFullscreen();
    else document.documentElement.requestFullscreen();
  } else return notice('Open Spin.exe to use Windows controls.');
  settings({config,wall});
}
function receive(data) {
  switch(data.type) {
    case 'song': song(data); break;
    case 'clock': timing(data); break;
    case 'options': settings(data); break;
    case 'words':
      if(data.id!==track.id || !config.automatic || config.lyrics==='off' || localWords) break;
      lines=parseLrc(data.text||'');
      lyricStatus=lines.length?'Synced with LRCLIB':data.status;
      wordsInfo();
      if(!lines.length && !wall) notice(lyricStatus);
      render();
      break;
    case 'paper':
      if (data.art) body.style.setProperty('--paper','url("'+data.art+'")');
      else notice('Could not read a local Windows wallpaper.');
      break;
    case 'rest': resting=data.value; rest(); break;
    case 'notice': notice(data.text); break;
  }
}
function sleeping() {
  // Explorer's icon surface can obscure the browser without obscuring the wallpaper.
  return resting || (document.hidden && !(host && wall));
}
function rest() {
  body.classList.toggle('rest',sleeping());
  render();
}
function openPanel(id) {
  $('aside').hidden=$('#shade').hidden=!id;
  all('section').forEach(s=>s.hidden=s.id!==id);
  $('aside').scrollTop=0;
  if(id) $('#dismiss').focus();
  if(id==='log') showHistory();
}
all('[data-panel]').forEach(b=>b.onclick=()=>openPanel(b.dataset.panel));
all('nav button').forEach(b=>b.onclick=()=>send('scene:'+b.dataset.scene));
all('[data-mode]').forEach(b=>b.onclick=()=>send('lyrics:'+b.dataset.mode));
all('[data-toggle]').forEach(b=>b.onclick=()=>send(b.dataset.toggle));
$('#dismiss').onclick=$('#shade').onclick=()=>openPanel();
$('#hide').onclick=()=>{openPanel();send('hide')};
$('#fullscreen').onclick=()=>{full=!full;send('fullscreen')};
$('#prev').onclick=()=>send('prev');
$('#next').onclick=()=>send('next');
$('#deck').onclick=$('#toggle').onclick=()=>send(track.title?'toggle':'openSpotify');
$('#seek').oninput=()=>{scrubbing=true;drawProgress(Number($('#seek').value))};
$('#seek').onchange=()=>{scrubbing=false;send('seek:'+$('#seek').value)};
$('#seek').onblur=()=>scrubbing=false;
document.onvisibilitychange=rest;
document.onkeydown=e=>{
  if (wall || e.repeat || e.ctrlKey || e.altKey || e.metaKey) return;
  if (e.key==='Escape') {
    if (!$('aside').hidden) openPanel();
    else if (body.classList.contains('clean')) body.classList.remove('clean');
    else if(full) $('#fullscreen').click();
  } else if ($('aside').hidden) {
    if(e.key==='f') $('#fullscreen').click();
    if(e.key==='h') body.classList.toggle('clean');
    if(e.code==='Space' && e.target.tagName!=='BUTTON') {e.preventDefault();$('#toggle').click()}
  }
};
function position() {
  const p=clock.position+(clock.playing?(performance.now()-received)/1000:0);
  return Math.max(0,Math.min(clock.duration||Infinity,p));
}
function time(n) {
  return Math.floor(n/60)+':'+String(Math.floor(n%60)).padStart(2,'0');
}
function drawProgress(p) {
  $('#elapsed').textContent=time(p);
  $('#duration').textContent=time(clock.duration);
  $('#seek').max=Math.floor(clock.duration)||1;
  $('#seek').value=Math.floor(p);
  $('#seek').style.setProperty('--p',clock.duration?p/clock.duration*100+'%':'0%');
  $('#seek').disabled=!clock.duration || !clock.seek;
}
function render() {
  clearTimeout(tickTimer);
  if (sleeping()) return;
  const p=position();
  if (!wall&&!scrubbing) drawProgress(p);
  let line='';
  if(config.lyrics!=='off') {
    for(let i=lines.length-1;i>=0;i--) {
      if(lines[i].at<=p) {line=lines[i].text;break}
    }
    if(lines.length && !line) line='♪';
  }
  if ($('#line').textContent!==line) $('#line').textContent=$('#vellum').textContent=line;
  if(body.classList.contains('has-line')!==!!line) {
    body.classList.toggle('has-line',!!line);
    fitTitle();
  }
  const timed=lines.length && config.lyrics!=='off';
  if (clock.playing && (!wall || timed)) tickTimer=setTimeout(render,timed?125:500);
}
function timing(data) {
  received=performance.now();
  clock=data;
  const playing=!!track.title&&clock.playing;
  body.classList.toggle('playing',playing);
  $('#toggle use').setAttribute('href',playing?'#pause':'#play');
  const caption=track.title?(playing?'Pause':'Play'):'Open Spotify';
  $('#toggle').title=$('#deck').title=caption;
  $('#toggle').setAttribute('aria-label',caption);
  $('#state').textContent=track.title?(playing?'Now playing':'Paused')+(track.source?'  ·  '+track.source:''):'On standby';
  if(playing && (written!==track.id || track.art!==lastArt)) savePlay();
  render();
}
let lastArt;
function song(data) {
  if (data.id===track.id && data.title===track.title && data.art===track.art && data.error===track.error) return;
  const changed=track.id!==data.id;
  track=data;
  const idle=!track.title;
  body.classList.toggle('idle',idle);
  if(changed) {
    cleared=false;
    lines=[];
    localWords=false;
    lyricStatus='';
    scrubbing=false;
    loadWords();
    updateStack();
  }
  $('#song').textContent=track.title||'Ready to spin';
  fitTitle();
  $('#song').title=track.title||'';
  $('#artist').textContent=track.error||(idle?'Play a song in Spotify or Apple Music':[track.artist,track.album].filter(Boolean).join('  ·  '));
  $('#artist').title=$('#artist').textContent;
  $('#art').src=$('.label img').src=track.art||'cover.png';
  $('#sleeve').title=track.album||'';
  $('#prev').disabled=$('#next').disabled=idle;
  wordsInfo();
  if (changed || idle) timing({playing:false,position:0,duration:0});
  else timing({...clock,position:position()});
}

// One local database shared by all Spin windows. Playback IDs deduplicate screens.
const db=new Promise((resolve,reject)=>{
  const req=indexedDB.open('Spin',1);
  req.onupgradeneeded=()=>{
    req.result.createObjectStore('plays',{keyPath:'id'}).createIndex('time','date');
    req.result.createObjectStore('lyrics');
  };
  req.onsuccess=()=>resolve(req.result);
  req.onerror=()=>reject(req.error);
});
const bus=typeof BroadcastChannel!=='undefined'?new BroadcastChannel('spin-library'):null;
if(bus) bus.onmessage=({data})=>{
  if(data==='words') loadWords();
  if(data==='clear') {cleared=true;updateStack()}
};
function dbError() {notice('Could not access local history or lyrics. Check free disk space.')}
async function store(name,op) {
  const database=await db;
  return new Promise((resolve,reject)=>{
    const tx=database.transaction(name,'readwrite');
    const req=op(tx.objectStore(name));
    tx.oncomplete=()=>resolve(req.result);
    tx.onabort=()=>reject(tx.error);
  });
}
async function historyRows(count=Infinity) {
  const database=await db;
  return new Promise((resolve,reject)=>{
    const rows=[];
    const req=database.transaction('plays').objectStore('plays').index('time').openCursor(null,'prev');
    req.onsuccess=()=>{
      const cursor=req.result;
      if(!cursor || rows.length>=count) return resolve(rows);
      rows.push(cursor.value);
      cursor.continue();
    };
    req.onerror=()=>reject(req.error);
  });
}
async function thumbnail(art) {
  if(!art) return '';
  const img=new Image();
  img.src=art;
  await img.decode();
  const c=document.createElement('canvas');
  c.width=c.height=320;
  c.getContext('2d').drawImage(img,0,0,320,320);
  return c.toDataURL('image/jpeg',.83);
}
function savePlay() {
  if(cleared) return;
  const {id,title,artist,album,art}=track;
  written=id;
  lastArt=art;
  const date=Date.now();
  writing=writing.then(async()=>{
    const img=await thumbnail(art).catch(()=>'');
    const old=await store('plays',s=>s.get(id));
    if (!old || (img && old.img!==img))
      await store('plays',s=>s.put({id,date:old?.date||date,title,artist,album,img}));
    if(!$('#log').hidden) showHistory();
  }).catch(dbError);
}
async function updateStack() {
  try {
    await writing;
    const rows=(await historyRows(6)).filter(r=>r.id!==track.id);
    all('#stack span').reverse().forEach((el,i)=>{
      el.querySelector('img')?.remove();
      if(!rows[i]) return;
      const img=new Image();
      img.src=rows[i].img||'cover.png';
      img.alt=rows[i].album||rows[i].title;
      el.append(img);
    });
  } catch {dbError()}
}
async function showHistory() {
  active($('#songs'),!albums); active($('#albums'),albums);
  const list=$('#rows');
  try {
    const rows=await historyRows();
    const seen=new Set();
    list.replaceChildren();
    for(const item of rows) {
      const key=(item.album||item.title)+'\n'+item.artist;
      if(albums&&seen.has(key)) continue;
      seen.add(key);
      const row=document.createElement('div');
      row.className='row';
      const image=new Image();
      image.loading='lazy';
      image.src=item.img||'cover.png';
      const text=document.createElement('div');
      const title=document.createElement('strong');
      title.textContent=albums?item.album||item.title:item.title;
      const label=document.createElement('small');
      label.textContent=[item.artist,!albums&&item.album].filter(Boolean).join(' · ');
      text.append(title,label);
      row.title=title.textContent+' — '+label.textContent;
      row.append(image,text);
      list.append(row);
    }
    $('#clear').hidden=!rows.length;
    if (!rows.length) {
      const p=document.createElement('p');
      p.textContent='Start playing music to build your stack. Songs and albums you play while Spin is running appear here.';
      list.append(p);
    }
  } catch {dbError()}
}
$('#songs').onclick=()=>{albums=false;showHistory()};
$('#albums').onclick=()=>{albums=true;showHistory()};
$('#clear').onclick=async()=>{
  if(!clearTimer) {
    $('#clear').textContent='Confirm clear';
    clearTimer=setTimeout(()=>{clearTimer=null;$('#clear').textContent='Clear history'},4000);
    return;
  }
  cleared=true;
  await writing;
  await store('plays',s=>s.clear());
  bus?.postMessage('clear');
  updateStack();
  showHistory();
};

function parseLrc(text) {
  const offset=Number(text.match(/\[offset:([+-]?\d+)\]/i)?.[1]||0)/1000;
  const result=[];
  for(const line of text.split(/\r?\n/)) {
    const stamp=/\[(\d+):([0-5]\d(?:[.:]\d+)?)\]/g;
    const words=line.replace(stamp,'').trim();
    for(const m of line.matchAll(stamp)) result.push({at:Number(m[1])*60+Number(m[2].replace(':','.'))-offset,text:words});
  }
  return result.sort((a,b)=>a.at-b.at);
}
let lyricStatus='',localWords=false,wordRequest=0;
function wordsKey(){return JSON.stringify([track.artist,track.title])}
function wordsInfo(){
  $('#lyricInfo').textContent=!track.title?'Start a song to see lyrics.':
    config.lyrics==='off'?'Choose a placement above to display lyrics.':
    localWords?'Using your local .lrc file.':lyricStatus||'Turn on Automatic lyrics or choose a timed .lrc file.';
  $('#import').disabled=!track.title;
  $('#forget').hidden=!localWords;
  $('#retry').hidden=!track.title || !config.automatic || config.lyrics==='off' || !!lines.length;
}
$('#retry').onclick=()=>loadWords(true);
async function loadWords(retry=false){
  const request=++wordRequest;
  const key=wordsKey();
  let saved=null;
  try {
    saved=track.title?await store('lyrics',s=>s.get(key)):null;
  } catch {dbError()}
  if(request!==wordRequest || key!==wordsKey()) return;
  lines=saved||[];
  localWords=!!lines.length;
  lyricStatus='';
  if(host && track.id && !localWords && config.automatic && config.lyrics!=='off') {
    lyricStatus='Looking for timed lyrics…';
    send('lookup:'+track.id+(retry?':retry':''));
  }
  wordsInfo();
  render();
}
let importing;
$('#import').onclick=()=>{importing=wordsKey();$('#lrc').click()};
$('#lrc').onchange=async e=>{
  const file=e.target.files[0];
  if(!file) return;
  e.target.value='';
  if(file.size>1024*1024) return notice('Choose an LRC file under 1 MB.');
  const cues=parseLrc(await file.text());
  if(!cues.length) return notice('No timestamps found. Use [mm:ss.xx] before each line.');
  try{
    await store('lyrics',s=>s.put(cues,importing));
    bus?.postMessage('words');
    if(config.lyrics==='off') send('lyrics:wall');
    loadWords();
    openPanel();
  } catch {dbError()}
};
$('#forget').onclick=async()=>{
  await store('lyrics',s=>s.delete(wordsKey()));
  bus?.postMessage('words');
  loadWords();
};

song({title:''});
settings({config,wall:engine});
if(host) {
  host.addEventListener('message',e=>receive(e.data));
  host.postMessage('ready');
} else if(engine) {
  let playing=false, art='', serial=0;
  window.wallpaperRegisterMediaPropertiesListener(e=>{
    if(track.title===e.title && track.artist===e.artist && track.album===e.albumTitle) return;
    song({title:e.title,artist:e.artist,album:e.albumTitle,art,id:Date.now()+'-'+serial++});
    timing({...clock,playing});
  });
  window.wallpaperRegisterMediaThumbnailListener(e=>{
    art=e.thumbnail&&!e.thumbnail.endsWith(',')?e.thumbnail:'';
    if(track.title) song({...track,art});
  });
  window.wallpaperRegisterMediaPlaybackListener(e=>{
    playing=e.state===window.wallpaperMediaIntegration.PLAYBACK_PLAYING;
    timing({...clock,position:position(),playing});
  });
  window.wallpaperRegisterMediaTimelineListener(e=>timing({playing,position:e.position,duration:e.duration}));
  window.wallpaperPropertyListener={
    applyUserProperties(p) {
      if(p.scene) config.scene=Number(p.scene.value);
      settings({config,wall:true});
    },
    setPaused(value) {resting=value;rest()}
  };
}
