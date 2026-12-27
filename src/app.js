'use strict';
const $=s=>document.querySelector(s),el=(tag,cls='',txt='')=>{let e=document.createElement(tag);e.className=cls;e.textContent=txt;return e};
const paths={inbox:'M3 13 6 4h12l3 9v7H3z M3 13h5l2 3h4l2-3h5',mail:'M3 5h18v14H3z M3 6l9 7 9-7',star:'M12 2l3 6.5 7 1-5 5 1.2 7L12 18l-6.2 3.5L7 14.5l-5-5 7-1z',archive:'M3 4h18v4H3z M5 8v12h14V8 M10 12h4',trash:'M3 6h18 M9 6V3h6v3 M6 6l1 15h10l1-15 M10 10v7 M14 10v7',plane:'M2 10 22 2 14 22l-3-9z M11 13 22 2',pen:'M13 5H5v15h15v-8 M10 15l1-4L19 3l3 3-8 8z',exit:'M10 4H4v16h6 M9 12h12l-4-4 M21 12l-4 4',close:'M5 5l14 14M5 19 19 5',menu:'M3 6h18M3 12h18M3 18h18',refresh:'M20 5v6h-6 M20 11a8 8 0 1 0-1 6',search:'M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0 M15 15l6 6',left:'M15 5l-7 7 7 7',right:'M9 5l7 7-7 7',reply:'M10 5 3 12l7 7v-4q8-1 11 4 0-10-11-10z',download:'M12 3v12l5-5 M12 15l-5-5 M4 16v5h16v-5',copy:'M9 9h11v12H9z M5 15H3V3h11v2',restore:'M4 5v6h6 M4 11a8 8 0 1 1 2 7'};
function icon(name){let s=document.createElementNS('http://www.w3.org/2000/svg','svg');s.setAttribute('viewBox','0 0 24 24');s.setAttribute('aria-hidden','true');s.innerHTML='<path fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" d="'+paths[name]+'"/>';return s}
document.querySelectorAll('[data-i],.logo').forEach(e=>e.prepend(icon(e.dataset.i||'plane')));
const folders={inbox:'Inbox',unread:'Unread',star:'Starred',archive:'Archive',trash:'Trash'};
let folder='inbox',page=0,current=null,box=null,seq=0,toastTimer,queryTimer;
function notify(msg){$('#toast').textContent=msg;$('#toast').hidden=false;clearTimeout(toastTimer);toastTimer=setTimeout(()=>$('#toast').hidden=true,3600)}
function reset(){sessionStorage.removeItem("key");$("#password").value="";$('#login').hidden=false;$('#app').classList.remove('reading');$('aside').classList.remove('open');$('#search').value='';folder='inbox';page=0;$('#app').hidden=true;$('#compose').close();$('#send').reset();$('#items').replaceChildren();$('#content').replaceChildren();current=box=null;seq++}
async function api(op,o={}){
 let r=await fetch('/api',{method:'POST',headers:{'Content-Type':'application/json','X-Session':sessionStorage.key||''},body:JSON.stringify({op,...o})});
 if(r.status===401){reset();throw Error(op==='login'?'Check your password or request a new key.':'Session expired. Sign in again.')}
 if(!r.ok)throw Error('Request failed.');
 let v=await r.json();if(v.error)throw Error(v.error);return v
}
function run(fn){return (...args)=>Promise.resolve().then(()=>fn(...args)).catch(e=>notify(e.message))}
function btn(i,label,fn,visible=false){let b=el('button');b.type='button';b.title=label;b.setAttribute('aria-label',label);b.append(icon(i));if(visible)b.append(el('span','',label));b.onclick=run(fn);return b}
function empty(text,desc=''){let e=el('div','empty');e.append(icon('plane'),el('b','',text),el('p','',desc));return e}
function date(m,long=false){let d=new Date(m.received_at);return d.toLocaleString('en-US',long?{day:'numeric',month:'long',hour:'2-digit',minute:'2-digit'}:d.toDateString()===new Date().toDateString()?{hour:'2-digit',minute:'2-digit'}:{day:'numeric',month:'short'})}
function back(){current=null;$('#app').classList.remove('reading');$('#tools').hidden=true;$('#content').replaceChildren(empty('Select a message','It will appear here.'));if(box)render()}
function nav(){
 $('nav').replaceChildren();for(const [id,title] of Object.entries(folders)){
 let b=btn(id==='unread'?'mail':id,title,async()=>{$('aside').classList.remove('open');folder=id;page=0;$('#search').value='';back();await refresh(true)},true);
 if(id===folder)b.className='active';if(id==='inbox'&&box.unread)b.append(el('b','',box.unread));$('nav').append(b)
 }
}
function render(){
 nav();$('#title').textContent=folders[folder];$('#addr').textContent=box.addr;$('#addr').title=box.addr;
 $('#usage').textContent=(box.size<1048576?Math.ceil(box.size/1024)+' KiB':(box.size/1048576).toFixed(1)+' MiB')+' of '+(box.quota%1073741824===0?box.quota/1073741824+' GiB':box.quota/1048576+' MiB');
 $('#range').textContent=box.total?(page*40+1)+'–'+(page*40+box.items.length)+' of '+box.total:'No messages';
 $('#prev').disabled=!page;$('#next').disabled=(page+1)*40>=box.total;
 let list=$('#items');list.replaceChildren();
 if(!box.items.length)list.append(empty($('#search').value?'No matches':'Nothing here yet',folder==='inbox'&&!$('#search').value?'Send your first message to '+box.addr:''));
 for(const m of box.items){
 let row=el('div','mail'+(m.flags&1?'':' unread')+(m.id===current?.id?' chosen':''));row.tabIndex=0;
 let top=el('div','row'),sub=el('div','row subject');top.append(el('span','',m.name||m.from||'Unknown sender'),el('time','',date(m)));
 let star=btn('star',m.flags&2?'Remove star':'Star message',()=>toggle(m,'star',2));if(m.flags&2)star.className='starred';
 sub.append(el('span','',m.subject||'No subject'),star);row.append(top,sub);row.onclick=run(e=>{if(!e.target.closest('button'))return openMail(m)});row.onkeydown=e=>{if(e.key==='Enter'&&e.target===row)run(openMail)(m)};list.append(row)
 }
}
async function refresh(auto=false){
 let request=++seq;const data=await api('list',{folder,q:$('#search').value.trim(),page});if(request!==seq)return;
 box=data;if(page&&!box.items.length){page--;return refresh()}
 if(current&&!box.items.some(m=>m.id===current.id)&&folder!=='unread')back();
 render();
 if(auto&&!current&&box.items.length&&innerWidth>700&&(box.items[0].flags&1))await openMail(box.items[0])
}
async function toggle(m,flag,bit){
 let r=await api('flag',{id:m.id,flag,on:!(m.flags&bit)});m.flags=r.flags;
 if(current?.id===m.id){current.flags=r.flags;if(flag==='star')tools(current);else back()}
 await refresh()
}
function tools(m){
 let t=$('#tools');t.hidden=false;
 let b=btn('left','Back to list',back);b.id='back';
 t.replaceChildren(b,btn('reply','Reply',()=>compose(m),true),btn('mail',m.flags&1?'Mark unread':'Mark read',()=>toggle(m,'read',1)),btn('archive',m.flags&4?'Move to inbox':'Archive message',()=>toggle(m,'archive',4)),btn('download','Download original .eml',async()=>{
 let res=await api('download',{id:m.id}),a=el('a');let blob=new Blob([Uint8Array.from(atob(res.eml),c=>c.charCodeAt(0))],{type:'message/rfc822'});a.href=URL.createObjectURL(blob);a.download='FlyMail-'+m.id+'.eml';a.click();setTimeout(()=>URL.revokeObjectURL(a.href),10000)
 }),btn(m.flags&8?'restore':'trash',m.flags&8?'Restore':'Move to trash',()=>toggle(m,'trash',8)))
 if(m.flags&8)t.append(btn('trash','Delete permanently',async()=>{if(confirm('Permanently delete this message?')){await api('purge',{id:m.id});back();await refresh();notify('Message deleted')}}))
}
async function openMail(m){
 current=m;$('#app').classList.add('reading');render();let c=$('#content');c.replaceChildren(empty('Loading…'));$('#tools').hidden=true;
 let v;try{v=await api('read',{id:m.id})}catch(err){if(current===m){tools(m);c.replaceChildren(empty('Cannot display this message','Use the download button to save the original.'))}return}if(current!==m)return;
 m.replyOptions=v.reply_options;
 c.replaceChildren(el('h2','',m.subject||'No subject'));
 let person=el('div','person row'),who=el('div');who.append(el('strong','',m.name||m.from||'Unknown sender'),el('p','dim',(m.name?m.from+' · ':'')+'To '+(v.to||box.addr)));
 person.append(el('div','avatar',(m.name||m.from||'?')[0].toUpperCase()),who,el('time','',date(m,true)));c.append(person);
 if(v.envelope_to&&v.envelope_to!==v.to)c.append(el('p','dim','Delivered to '+v.envelope_to));
 if(v.reply_to&&v.reply_to!==m.from)c.append(el('p','dim','Reply to '+v.reply_options.join(', ')));
 let code=(m.subject+' '+v.body).match(/(?:код|code|pin|otp)[^0-9]{0,36}([0-9]{4,8})(?![0-9])/i)?.[1];
 if(code){let copy=btn('copy','Copy code',async()=>{await navigator.clipboard.writeText(code);notify('Code copied')});copy.append(code);copy.className='code';c.append(copy)}
 c.append(el('div','body',v.body||'This message has no text.'));
 if(v.attachments||v.truncated)c.append(el('p','dim',(v.truncated?'Showing a partial preview. ':'')+'Download the original .eml for attachments and full text.'));
 c.scrollTop=0;tools(m);
 if(!(m.flags&1)){await api('flag',{id:m.id,flag:'read',on:true});m.flags|=1;if(current===m){tools(m);await refresh()}}
}
let replyId;
$('#send').onreset=()=>{
 replyId=undefined;
 $('#choices').hidden=true;
 $('#recipients').replaceChildren();
};
$('#recipients').onchange=()=>{$('#to').value=$('#recipients').value};
function compose(m){
 if(m||replyId){
  if($('#body').value&&!confirm('Discard this draft?'))return;
  $('#send').reset();
 }
 if(m){
  replyId=m.id;
  const addresses=m.replyOptions||[m.from];
  $('#to').value=addresses[0]||'';
  if(addresses.length>1){
   $('#choices').hidden=false;
   for(const address of addresses)$('#recipients').add(new Option(address,address));
  }
  $('#subj').value=/^re:/i.test(m.subject)?m.subject:'Re: '+m.subject;
 }
 $('#sendError').textContent='';$('#notice').textContent=box.relay?'':'Local delivery only. Send to '+box.addr+' or its tagged addresses.';
 $('#compose').showModal();$(m?'#body':'#to').focus()
}
$('#send').onsubmit=async e=>{e.preventDefault();let b=$('#send .primary');b.disabled=true;try{
 await api('send',{to:$('#to').value.trim(),subject:$('#subj').value,body:$('#body').value,reply_to_id:replyId});$('#compose').close();$('#send').reset();notify('Message sent');await refresh()
 }catch(err){$('#sendError').textContent=err.message}finally{b.disabled=false}};
$('#cancel').onclick=()=>$('#compose').close();$('#write').onclick=$('#new').onclick=()=>{$('aside').classList.remove('open');compose()};
$('#menu').onclick=()=>$('aside').classList.add('open');$('#closeNav').onclick=()=>$('aside').classList.remove('open');
$('#search').oninput=()=>{clearTimeout(queryTimer);queryTimer=setTimeout(run(()=>{page=0;back();return refresh()}),250)};
$('#prev').onclick=run(()=>{page--;back();return refresh()});$('#next').onclick=run(()=>{page++;back();return refresh()});$('#refresh').onclick=run(()=>refresh());
$('#logout').onclick=run(async()=>{try{await api('logout')}finally{reset()}});
async function login(code){
 try{if(code)sessionStorage.key=(await api('login',{code})).key;$('#password').value='';$('#authError').textContent='';back();await refresh(true);$('#login').hidden=true;$('#app').hidden=false}
 catch(err){$('#authError').textContent=err.message}
}
$('#auth').onsubmit=e=>{e.preventDefault();login($('#password').value)};
history.replaceState(null,'','/');if(sessionStorage.key)login();
setInterval(()=>{if(!document.hidden&&box&&!$('#compose').open)run(()=>refresh())()},30000);
