'use strict';
const $ = id => document.getElementById(id);
const icons = {
  code:'M7 7l-5 5 5 5M17 7l5 5-5 5M14 4l-4 16',
  download:'M12 3v12m-5-5 5 5 5-5M4 15v5h16v-5',
  refresh:'M3 11a9 9 0 0 1 15-6l3 3m0-5v5h-5M21 13a9 9 0 0 1-15 6l-3-3m0 5v-5h5',
  reset:'M3 11a9 9 0 1 1 2 7M3 5v6h6',
  prev:'M15 6l-6 6 6 6', next:'M9 6l6 6-6 6',
  minus:'M5 12h14', plus:'M5 12h14M12 5v14', close:'M5 5l14 14M19 5 5 19',
  fit:'M9 4H4v5M15 4h5v5M4 15v5h5M20 15v5h-5',
  file:'M5 3h9l5 5v13H5zM14 3v6h5M9 13h6M9 17h4'
};
for (const el of document.querySelectorAll('[data-icon]')) {
  el.innerHTML = '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="'+icons[el.dataset.icon]+'"/></svg>';
}
function tabs(name, choices, initial) {
  for (const [value,text] of Object.entries(choices)) {
    const label=document.createElement('label'), input=document.createElement('input'), span=document.createElement('span');
    input.name=name; input.type='radio'; input.value=value; input.defaultChecked=value===initial;
    span.textContent=text;
    label.append(input,span); $(name).append(label);
  }
}
tabs('mode',{practice:'练习版',answers:'答案版',full:'解析版'},'answers');
tabs('density',{compact:'紧凑',standard:'标准',spacious:'宽松'},'compact');
tabs('columns',{1:'单栏',2:'双栏'},'2');
const chosen = name => $('form').elements.namedItem(name).value;
let bank, pool=[], result, current=1, scale=1, generation=0, view=0, imageUrl, rawBody;
const stage=$('stage'), sheet=$('sheet');
function status(text,kind=''){ $('state').textContent=text; $('state').className=kind; }
function notice(text=''){ $('message').textContent=text; $('message').hidden=!text; }
function failure(err){
  result=null;controls();
  status('生成失败','fail'); notice(err.message); $('paper').hidden=true;
  $('download').disabled=true; $('stats').textContent='请检查设置后重新生成';
}
async function request(path,opts){
  const r=await fetch(path,opts);
  if(!r.ok) throw new Error('HTTP '+r.status+' · '+await r.text());
  return r;
}
function syncRange(clamp=false){
  if (clamp) {
    $('start').value=Math.max(1,Math.min(pool.length,Number($('start').value)||1));
    $('count').value=Math.max(1,Math.min(pool.length-$('start').value+1,Number($('count').value)||1));
  }
  $('start').max=pool.length;
  $('count').max=Math.max(1,pool.length-Number($('start').value)+1);
  $('range').textContent='可选 '+pool.length.toLocaleString('zh-CN')+' 题';
  $('keyRow').hidden=chosen('mode')!=='answers';
}
function filter(){
  pool=bank.rows.map((_,i)=>i).filter(i=>!$('chapter').value || bank.paths[i].slice(0,2).join(' / ')===$('chapter').value);
  $('start').value=1; syncRange(true);
}
const rowsOf = body => body.items || body.questions || body;
function previewRequest(){
  return build(bank.rows.slice(0,3).map((_,i)=>i),bank.title);
}
function selectedRequest(){
  const start=Number($('start').value)-1;
  const ids=pool.slice(start,start+Number($('count').value));
  const title=$('chapter').value
    ? $('chapter').value.replace(' / ', ' · ')
    : ids.length===bank.rows.length ? bank.title : '练习册';
  return build(ids,title);
}
function build(ids,title){
  const spec={title,density:chosen('density'),contents:$('contents').checked?'compact':'none',chapter_headings:'first'};
  if(bank.paths){
    spec.sections=[];
    let previous;
    ids.forEach((id,i)=>{
      const path=bank.paths[id], key=JSON.stringify(path);
      if(previous!==key) spec.sections.push({start:i+1,path});
      previous=key;
    });
  }
  const mode=chosen('mode');
  if(mode!=='practice'){
    spec.solutions=ids.map(i=>mode==='full'?bank.solutions[i]:{answer:bank.solutions[i].answer});
    if(mode==='answers')spec.answer_columns=Number(chosen('columns'));
  }
  if(bank.notes){
    const notes=ids.map(i=>bank.notes[i]??null);
    if(notes.some(Boolean))spec.notes=notes;
  }
  return {document:spec,questions:ids.map(i=>bank.rows[i])};
}
// Only one expensive PDF job at a time. A newer edit replaces the queued job.
let timer, pending, running=false, focus=null;
let exporting=false, revision=0, exportController=null;
function cancelExport(){
  if(exportController){
    const prev=exportController;
    exportController=null;
    exporting=false;
    prev.abort();
  }
}
function syncDownload(){
  const count=rawBody?rowsOf(rawBody).length:$('count').value;
  const invalid=!rawBody&&!$('form').checkValidity();
  $('download').disabled=exporting||!result||invalid;
  $('downloadLabel').textContent=exporting?'正在导出…':invalid?'下载 PDF':'下载 '+count+' 题 PDF';
}
const post=body=>({method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(body)});
$('download').onclick=async()=>{
  if(exporting||!result||(!rawBody&&!$('form').reportValidity()))return;
  const ticket=revision;
  const body=rawBody||selectedRequest();
  const controller=new AbortController();
  exportController=controller;
  exporting=true;
  syncDownload();
  try{
    const opts=rawBody?{signal:controller.signal}:{...post(body),signal:controller.signal};
    const response=rawBody?await request(result.url,opts):await request('/export',opts);
    const pdf=await response.blob();
    if(ticket!==revision||controller.signal.aborted)return;
    const link=document.createElement('a');
    link.download=(body.document?.title||'练习册')+'.pdf';
    link.href=URL.createObjectURL(pdf);
    link.click();
    setTimeout(()=>URL.revokeObjectURL(link.href),60000);
  }catch(e){
    if(e.name!=='AbortError'&&ticket===revision){status('导出失败','fail');$('stats').textContent=e.message;}
  }finally{
    if(exportController===controller){exportController=null;exporting=false;syncDownload();}
  }
};
function schedule({delay=0, first=false, target=null, raw=false, body=null}={}){
  cancelExport();
  clearTimeout(timer);
  pending=null;
  const ticket=++generation;
  ++revision;
  ++view;
  if(first||rawBody!=null)focus='first';
  else if(target)focus=target;
  result=null;
  rawBody=body;
  controls();
  $('links').replaceChildren();
  $('download').disabled=true;
  $('render').disabled=false;
  status('正在更新');
  $('stats').textContent='正在更新预览…';
  if($('paper').hidden)notice('正在排版，请稍候…');
  const queue=()=>{
    if(ticket!==generation)return;
    pending={ticket,raw,body};
    $('render').disabled=true;
    drain();
  };
  if(delay)timer=setTimeout(queue,delay);
  else queue();
}
async function drain(){
  if(running)return;
  running=true;
  try{
    while(pending){
      const job=pending;
      pending=null;
      await render(job);
    }
  }finally{
    running=false;
    $('render').disabled=false;
  }
}
function controls(){
  for (const button of document.querySelectorAll('nav button, nav input, nav select')) button.disabled=!result;
  $('prev').disabled=!result||current<=1; $('next').disabled=!result||current>=result.pages;
  $('minus').disabled=!result||scale<=0.35; $('plus').disabled=!result||scale>=2.5;
}
function zoom(z){
  scale=Math.max(.35,Math.min(2.5,z));
  $('paper').style.width=Math.round(794*scale)+'px';
  $('zoom').textContent=Math.round(100*scale)+'%';controls();
}
async function display(n,x=0,y=0,doc=result,keepScroll=false){
  if (!doc) return;
  const ticket=++view;
  n=Math.min(doc.pages,Math.max(1,Math.trunc(n)||1));
  try {
    const r=await request(doc.url+'/'+n);
    const links=JSON.parse(r.headers.get('X-Links'));
    const blob=await r.blob();
    if(ticket!==view)return;
    const url=URL.createObjectURL(blob);
    const nextImage=new Image();
    nextImage.src=url;
    try{
      await nextImage.decode();
      if(ticket!==view)return;
      sheet.src=url;
      if(imageUrl)URL.revokeObjectURL(imageUrl);
      imageUrl=url;
    }finally{
      if(imageUrl!==url)URL.revokeObjectURL(url);
    }
    result=doc;
    current=n; $('page').value=n;
    $('links').replaceChildren();
    for(const [dest,l,t,right,b,tx,ty] of links){
      const btn=document.createElement('button');
      btn.title='跳至第 '+dest+' 页';
      Object.assign(btn.style,{left:l/595.28*100+'%',top:t/841.89*100+'%',width:(right-l)/595.28*100+'%',height:(b-t)/841.89*100+'%'});
      btn.onclick=()=>display(dest,tx,ty);$('links').append(btn);
    }
    notice();$('paper').hidden=false;
    if(!keepScroll)stage.scrollTo(Math.max(0,x/595.28*$('paper').offsetWidth-40),y/841.89*$('paper').offsetHeight);
    $('jump').value='';controls();return true;
  }catch(e){ if(ticket===view)failure(e); }
}
async function render({ticket,raw,body}){
  try{
    if(!raw)body=previewRequest();
    const response=await request('/render',post(body));
    const data=await response.json();
    if(ticket!==generation)return;
    const appendix=data.targets.find(([name])=>name.startsWith('参考答案'));
    const start=body.document?.contents==='compact'?2:1;
    const page=focus==='first'?1:focus==='questions'?start:
      focus==='appendix'?(appendix?.[1]||start):Math.min(current,data.pages);
    const shown=await display(page,0,0,data,!focus && page===current);
    if(!shown || ticket!==generation)return;
    focus=null;
    const count=rowsOf(body).length;
    $('stats').textContent=raw
      ? 'JSON 调试 · '+count+' 题 · '+data.pages+' 页 · '+Math.ceil(data.size/1024)+' KB · '+data.ms+' ms'
      : '样例 '+count+' 题';
    syncDownload();
    $('page').max=data.pages; $('pages').textContent='/ '+data.pages;
    const select=$('jump'); select.replaceChildren(new Option('跳转至…',''),new Option('首页',1));
    for(const [title,page] of data.targets)select.add(new Option(title,page));
    select.add(new Option('末页',data.pages));
    status(raw?'JSON 预览':'样例预览','ok');
  }catch(e){if(ticket===generation)failure(e);}
}
$('form').onsubmit=e=>{e.preventDefault();if(bank)schedule();};
function rangeChanged(){
  cancelExport();
  syncRange();
  if(rawBody!==null)return schedule({first:true});
  ++revision;
  syncDownload();
}
$('form').oninput=e=>{
  if(!bank)return;
  if(e.target===$('chapter'))filter();
  if(['chapter','start','count'].includes(e.target.id))return rangeChanged();
  syncRange();
  const target=e.target.id==='contents'?'first':
    e.target.name==='density'||chosen('mode')==='practice'?'questions':'appendix';
  schedule({delay:100,target});
};
$('all').onclick=()=>{
  if(!bank)return;
  $('start').value=1;$('count').value=pool.length;rangeChanged();
};
$('resetSettings').onclick=()=>{if(bank){$('form').reset();filter();schedule({first:true});}};
$('page').onchange=()=>display(Number($('page').value));
$('page').onkeydown=e=>{if(e.key==='Enter')e.target.blur();};
$('prev').onclick=()=>display(current-1);
$('next').onclick=()=>display(current+1);
$('jump').onchange=()=>display(Number($('jump').value));
$('minus').onclick=()=>zoom(scale-.1);$('plus').onclick=()=>zoom(scale+.1);
$('zoom').onclick=()=>zoom(1);$('fit').onclick=()=>zoom(Math.min((stage.clientHeight-48)/1123,(stage.clientWidth-48)/794));
$('json').onclick=()=>{
  if(rawBody==null&&!$('form').reportValidity())return;
  const body=rawBody||selectedRequest();
  $('payload').value=JSON.stringify(body,null,rowsOf(body).length>100?0:2);
  $('error').textContent='';$('dialog').showModal();
};
$('copy').onclick=async()=>{
  try{await navigator.clipboard.writeText($('payload').value);$('copy').textContent='已复制';setTimeout(()=>$('copy').textContent='复制',1300);}
  catch{$('payload').select();$('error').textContent='请手动复制选中的内容';}
};
$('close').onclick=()=>$('dialog').close();
$('send').onclick=()=>{
  try{const body=JSON.parse($('payload').value);$('dialog').close();schedule({body,raw:true,first:true});}
  catch(e){$('error').textContent=e.message;}
};
async function init(){
  controls();
  try{
    bank=await (await request('/bank')).json();
    $('contentsRow').hidden=!bank.paths;
    $('chapter').replaceChildren(new Option(bank.title+' · 全部章节','',true,true));
    for(const chapter of new Set(bank.paths?.map(p=>p.slice(0,2).join(' / '))))$('chapter').add(new Option(chapter,chapter));
    if(!bank.solutions){
      for(const radio of $('mode').querySelectorAll('input')){
        const active=radio.value==='practice';
        radio.defaultChecked=active; radio.checked=active; radio.disabled=!active;
      }
    }
    $('json').disabled=false;filter();zoom(Math.min(1,(stage.clientWidth-48)/794));
    schedule({first:true});
  }catch(e){failure(e);}
}
init();
