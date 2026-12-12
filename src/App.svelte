<script lang="ts">
  import {onMount,tick} from 'svelte';
  import {invoke,isTauri} from '@tauri-apps/api/core';
  import {listen} from '@tauri-apps/api/event';
  import {getCurrentWindow} from '@tauri-apps/api/window';
  import {Moon,Sun,Contrast,Minus,CloudDownload,Cookie,ShieldCheck,ArrowLeft,FileText} from '@lucide/svelte';
  import {ArrowUpRight,ArrowDownToLine,Heart,Settings,ClipboardPaste,Link2,History,Folder,FolderOpen,FolderCog,ChevronDown,Check,Clapperboard,Layers,Music2,Scissors,X,Copy,RefreshCw,LoaderCircle,TriangleAlert,ListVideo,Trash2,ArrowRight,Clock3,Globe,Pause,Play,Square,Search,Download,Languages,RotateCcw} from '@lucide/svelte';
  import {parse,choose,languages,languageName,formats,resolutions,qualityLabel,seconds,size,time,platform,sourceUrl} from './media';
  import Poster from './Poster.svelte';
  import type {Options,Mode,Plan,Video} from './media';

  type Saved={id:string;title:string;label:string;path:string;bytes:number;date:number};
  type Progress={phase:string;percent:number;speed:string};
  type Job={key:number;id:string;title:string;folder:string;options:Options;video?:Video;plan?:Plan;thumbnail?:string;
    state:'wait'|'active'|'done'|'failed'|'cancelled';error?:string;progress?:Progress;saved?:Saved;stop?:boolean};
  type Dialog='support'|'settings'|'clear'|'exit'|'install'|'cookies';
  type CookieStatus={enabled:boolean;remember:boolean;warning:string|null;sites:string[]};
  type CookieAction='choose'|'enable'|'disable'|'remember'|'session'|'forget';
  const profiles=[{name:'Для монтажа',id:'edit' as const,icon:Clapperboard},{name:'Как есть',id:'raw' as const,icon:Layers},{name:'Только звук',id:'audio' as const,icon:Music2}];
  const card=(import.meta.env.VITE_DONATION_CARD||'').replace(/\D/g,'');
  const native=isTauri();
  function stored<T>(key:string,initial:T):T{
    try{return JSON.parse(localStorage.getItem('ltv.'+key)||'null')??initial}catch{return initial}
  }
  function store(key:string,value:unknown){try{localStorage.setItem('ltv.'+key,JSON.stringify(value))}catch{}}
  const themes=[
    {id:'dark',label:'Тёмная',icon:Moon},
    {id:'light',label:'Светлая',icon:Sun},
    {id:'cute',label:'Няшная',icon:Contrast}
  ] as const;
  type Theme=typeof themes[number];
  const savedTheme=stored<string>('theme','dark');
  let theme:Theme=themes.find(t=>t.id===savedTheme)??themes[0];
  const win=native?getCurrentWindow():null;
  let systemFrame=false,changingFrame=false,maximized=false,frameError='';
  $: customFrame=native&&!systemFrame;
  $: maximizeLabel=maximized?'Восстановить':'Развернуть';
  $: nextTheme=themes[(themes.indexOf(theme)+1)%themes.length];
  $: themeLabel='Сменить тему. Сейчас '+theme.label.toLowerCase()+', следующая — '+nextTheme.label.toLowerCase()+'.';
  $: {
    document.documentElement.dataset.theme=theme.id;
    store('theme',theme.id);
    win?.setTheme(theme.id==='dark'?'dark':'light').catch(message);
  }
  async function setFrame(enabled:boolean){
    if(!win||changingFrame)return;
    changingFrame=true;frameError='';
    try{
      await win.setDecorations(enabled);
      systemFrame=enabled;
      store('systemFrame',enabled);
      syncMaximized();
    }catch{
      frameError='Не удалось изменить рамку окна. Попробуй ещё раз.';
      message(frameError);
    }finally{changingFrame=false}
  }
  function syncMaximized(){win?.isMaximized().then(value=>maximized=value).catch(message)}
  let mode:Mode=stored('mode','edit'), ext=stored<string>('format','mp4'),quality=stored<number>('quality',1440);
  if(!Object.hasOwn(formats,mode))mode='edit';
  if(!formats[mode].includes(ext))ext=formats[mode][0];
  let language='',clip=false,start='00:00',end='00:30';
  let folder='',version='0.5.0',engine='',engineNote='',setupError='';
  let portable=false,checking=false,updating:''|'app'|'engine'='',updateProgress=0;
  let newApp='',newEngine='',appNote='',appChecked=false,engineChecked=false;
  $: updateAvailable=!!(newApp||newEngine);
  $: canUpdate=!checking&&!updating&&!pending&&!lookup;
  $: releaseTitle=newApp?'Скачать LTV Drop '+newApp+' с GitHub':'Последний релиз на GitHub';
  let page:'downloads'|'history'='downloads',dialog:HTMLDialogElement,modal:Dialog='settings',copied=false;
  let input='',field:HTMLInputElement,preview:Video|undefined,error='',lookup=0,serial=0;
  let timer:ReturnType<typeof setTimeout>,toastTimer:ReturnType<typeof setTimeout>,toast='';
  let jobs:Job[]=[],busy=false,paused=false,history:Saved[]=stored('history',[]),query='';
  let keep=stored('keep',true),plan:Plan|undefined;
  let cookies:CookieStatus={enabled:false,remember:true,sites:[],warning:null},cookieBusy=false,cookieError='',cookieNotice='';
  $: cookieLocked=cookieBusy||!!updating||busy||!!lookup;
  $: cookieSummary=cookies.warning?'Выбери файл заново':cookies.enabled?'По запросу сайта · '+cookies.sites.join(', '):
    cookies.sites.length?'Выключено · '+(cookies.remember?'Сохранено на этом ПК':'До выхода'):'Выключено';
  const sites=['YouTube','RUTUBE','TikTok','Instagram','VK Видео'];
  function message(s:unknown){toast=String(s);clearTimeout(toastTimer);toastTimer=setTimeout(()=>toast='',4300)}
  function show(next:Dialog){
    modal=next;copied=false;cookieError='';cookieNotice='';
    if(!dialog.open)dialog.showModal();
    dialog.scrollTop=0;
  }
  async function configureCookies(action:CookieAction){
    if(cookieLocked)return;
    cookieBusy=true;cookieError='';cookieNotice='';
    try {
      const state=await invoke<CookieStatus|null>('cookie_settings',{action});
      if(!state)return;
      cookies=state;
      cookieNotice=action==='forget'?'Cookies удалены из LTV Drop. Исходный файл не изменён.':
        action==='session'?'После выхода потребуется выбрать файл заново.':
        action==='remember'?(state.sites.length?'Cookies сохранены в профиле Windows.':'Запоминание включено.'):
        action==='disable'?'Cookies выключены.':'';
      // Discard any authenticated format choices when switching sessions.
      if(action!=='session'&&action!=='remember'){
        for(const job of jobs)if(job.state==='wait'&&job.video?.usedCookies)job.video=undefined;
        const retryLogin=error.includes('cookies.txt')&&state.enabled&&state.sites.some(s=>activeSites.has(s));
        if(preview?.usedCookies||retryLogin)change(input,0);
      }
    }catch(e){cookieError=String(e)}
    finally{cookieBusy=false}
  }
  function open(target:string){invoke('external',{target}).catch(message)}
  function reveal(path:string,select=false){invoke('reveal',{path,select}).catch(message)}
  async function pick(){try{folder=(await invoke<string|null>('pick_folder',{current:folder}))||folder}catch(e){message(e)}}
  async function checkUpdates(){
    if(!native||checking||updating)return;
    checking=true;appNote='';engineNote='';
    const appCheck=invoke<string|null>('check_release',{engine:null}).then(latest=>{
      newApp=latest||'';appChecked=true;
    }).catch(e=>{appNote=String(e);appChecked=false});
    const engineCheck=async()=>{
      try{
        engine=await invoke<string>('engine_version',{update:false});
        newEngine=await invoke<string|null>('check_release',{engine})||'';
        engineChecked=true;
      }catch(e){engineNote=String(e);engineChecked=false}
    };
    await Promise.all([appCheck,engineCheck()]);
    checking=false;
  }
  async function updateEngine(){
    if(!canUpdate)return;
    updating='engine';engineNote='';
    try{
      const old=engine;engine=await invoke<string>('engine_version',{update:true});
      if(engine===old&&newEngine){engineNote='Версия не изменилась. Попробуй позже.';return}
      newEngine='';engineChecked=true;
      engineNote=engine===old?'Установлена последняя версия.':'Загрузчик обновлён.';
    }catch(e){engineNote=String(e)}finally{updating=''}
  }
  async function installApp(){
    if(!canUpdate||!newApp||!portable)return;
    updating='app';updateProgress=0;appNote='';
    try{
      await invoke('install_release',{version:newApp});
    }catch(e){
      updating='';appNote=String(e);show('settings');
    }
  }
  async function copyCard(){
    try{await navigator.clipboard.writeText(card);copied=true}catch{copied=false;message('Выдели номер и нажми Ctrl+C.')}
  }
  function profile(next:Mode){
    mode=next;ext=formats[mode][0];if(mode==='raw')clip=false;
  }
  $: store('mode',mode);
  $: store('format',ext);
  $: store('quality',quality);
  $: store('keep',keep);
  $: entries=parse(input);
  $: activeSites=new Set(entries.ids.map(platform));
  $: multi=entries.ids.length>1;
  $: qs=preview&&!multi?resolutions(preview,ext):[4320,2160,1440,1080,720,480,360];
  $: actualQuality=quality===0?0:qs.find(n=>n<=quality)??qs.at(-1)??0;
  $: langs=preview&&!multi?languages(preview):[];
  $: selectedLanguage=langs.includes(language)?language:langs[0]||'';
  $: segmentError=clip&&(!(seconds(start)>=0&&seconds(end)>seconds(start))||!!preview&&preview.duration>0&&seconds(end)>preview.duration);
  $: options={mode,ext,quality:actualQuality,language:selectedLanguage,section:clip?[seconds(start),seconds(end)]:null} as Options;
  let planError='';
  $: {
    plan=undefined;planError='';
    if(preview)try{plan=choose(preview,options)}catch(e){planError=(e as Error).message}
  }
  $: ready=!!folder&&!setupError&&!entries.errors&&!!entries.ids.length&&!lookup&&!error&&!segmentError&&!updating&&(multi||!!plan);
  $: completed=jobs.filter(j=>['done','cancelled'].includes(j.state)).length;
  $: pending=jobs.filter(j=>['active','wait'].includes(j.state)).length;
  $: found=history.filter(h=>(h.title+' '+platform(h.id)+' '+h.label).toLowerCase().includes(query.trim().toLowerCase()));
  function cancelLookup(){
    clearTimeout(timer);
    if(lookup)invoke('cancel',{key:lookup}).catch(()=>{});
    lookup=0;
  }
  function change(text:string,delay=330){
    cancelLookup();input=text;preview=undefined;error='';language='';
    const {ids,errors}=parse(input);
    if(ids.length>1||!input.trim())clip=false;
    if(!input.trim())return;
    if(errors||!ids.length){error='Проверь ссылки. Нужны отдельные видео с площадок из списка выше.';return}
    if(ids.length>1)return;
    const key=++serial;lookup=key;
    timer=setTimeout(async()=>{
      try{
        const data=await invoke<Video>('inspect',{id:ids[0],key});
        if(lookup===key){preview=data;start='00:00';end=time(Math.min(30,data.duration||30))}
      }catch(e){if(lookup===key)error=String(e)}
      finally{if(lookup===key)lookup=0}
    },delay);
  }
  async function paste(){
    try{
      const text=await invoke<string>('paste_links');
      if(!parse(text).ids.length){message('Скопируй ссылку на видео и попробуй снова.');return}
      change(text.trim().split(/\s+/).join(' '),0)
    }catch(e){message(e)}
  }
  function fromClipboard(e:ClipboardEvent){
    const text=e.clipboardData?.getData('text/plain')?.trim()||'';
    if(parse(text).ids.length){e.preventDefault();change(text.split(/\s+/).join(' '),0)}
  }
  function refresh(){jobs=[...jobs]}
  function add(){
    if(!ready)return;
    let count=0;
    for(const key of entries.ids){
      const id=preview?.id||key;
      if(jobs.some(j=>j.id===id&&j.folder===folder&&['active','wait'].includes(j.state)&&JSON.stringify(j.options)===JSON.stringify(options)))continue;
      jobs.push({key:++serial,id,title:preview?.title||sourceUrl(id).replace('https://',''),folder,options:{...options},video:preview,thumbnail:preview?.thumbnail,state:'wait'});count++;
    }
    if(!count){message('Уже есть в очереди.');return}
    refresh();change('');pump();
    tick().then(()=>document.getElementById('queue')?.scrollIntoView({block:'nearest',behavior:'smooth'}));
  }
  async function pump(){
    if(busy||paused)return;
    const j=jobs.find(j=>j.state==='wait');if(!j)return;
    busy=true;j.state='active';j.progress={phase:'Получение данных',percent:0,speed:''};refresh();
    try{
      const v=j.video||await invoke<Video>('inspect',{key:j.key,id:j.id});
      if(j.stop)throw Error('Отменено');
      j.id=v.id;j.title=v.title;j.thumbnail=v.thumbnail;j.plan=choose(v,j.options);refresh();
      const f=await invoke<{path:string;bytes:number}>('download',{key:j.key,folder:j.folder,request:j.plan.request});
      const detail=j.options.section?' · '+j.options.section.map(time).join('–'):'';
      const row={...f,id:j.id,title:j.title,label:j.plan.label+detail,date:Date.now()};
      j.state='done';j.saved=row;
      if(keep){history=[row,...history].slice(0,500);store('history',history)}
    }catch(e){j.state=j.stop?'cancelled':'failed';j.error=String(e).replace(/^Error: /,'')}
    finally{busy=false;j.video=undefined;refresh();pump()}
  }
  function stop(j:Job){
    j.stop=true;
    if(j.state==='active')invoke('cancel',{key:j.key}).catch(message);else j.state='cancelled';
    refresh();
  }
  function retry(j:Job){j.stop=false;j.key=++serial;j.error='';j.state='wait';j.progress=undefined;j.plan=undefined;refresh();pump()}
  async function exit(){
    const active=jobs.find(j=>j.state==='active');paused=true;
    if(active)stop(active);
    for(let i=0;i<60&&busy;i++)await new Promise(r=>setTimeout(r,60));
    await getCurrentWindow().destroy()
  }
  onMount(()=>{
    if(!win){folder='Загрузки\\LTV Drop';return}
    if(stored<boolean>('systemFrame',false)===true)setFrame(true);
    syncMaximized();
    const resize=win.onResized(syncMaximized);
    invoke<{folder:string;version:string;portable:boolean;error?:string;cookies:CookieStatus}>('init').then(s=>{
      folder=s.folder;version=s.version;portable=s.portable;setupError=s.error||'';cookies=s.cookies;
    }).catch(e=>setupError=String(e));
    checkUpdates();
    const checkTimer=setInterval(()=>{if(!dialog.open)checkUpdates()},6*60*60*1000);
    const progress=listen<number>('update-progress',e=>updateProgress=e.payload);
    const off=listen<{key:number;progress:Progress}>('drop-progress',e=>{
      const job=jobs.find(j=>j.key===e.payload.key);
      if(job){job.progress=e.payload.progress;refresh()}
    });
    const close=win.onCloseRequested(event=>{
      if(pending||updating){event.preventDefault();if(updating)message('Дождись завершения обновления.');else show('exit')}
    });
    return ()=>{clearInterval(checkTimer);progress.then(f=>f());off.then(f=>f());close.then(f=>f());resize.then(f=>f());cancelLookup()}
  });
</script>

<svelte:window on:keydown={e=>{if(e.ctrlKey&&e.key.toLowerCase()==='v'&&!dialog.open&&page==='downloads'&&!(e.target instanceof HTMLInputElement)){e.preventDefault();paste()}}}/>
<header class:custom={customFrame} data-tauri-drag-region={customFrame?'deep':undefined}>
  <div class="head">
    <button class="brand" aria-label="LTV Drop · Открыть leadertv.ru" title="Открыть leadertv.ru" on:click={()=>open('site')}>
      <svg viewBox="0 0 48 48" aria-hidden="true">
        <rect x="1" y="2" width="46" height="44" rx="11" fill="var(--logo)"/>
        <path fill="#fff" transform="translate(4 6)" d="M3 5h20l13 11.2a2.3 2.3 0 0 1 0 3.6L23 31H3l6-9h9l-3.5 5L28 18 14.5 9l3.5 5H9z"/>
      </svg>
      <span>LTV <em>Drop</em></span>
    </button>
    <nav>
      <button class:current={page==='downloads'} on:click={()=>page='downloads'}>Загрузки {#if pending}<small>{pending}</small>{/if}</button>
      <button class:current={page==='history'} on:click={()=>page='history'}>История</button>
    </nav>
    <div class="spacer"></div>
    <button class="site" on:click={()=>open('site')} title="Наш сайт · https://leadertv.ru">Наш сайт <ArrowUpRight size={16}/></button>
    <button class="soft support" title="Поддержать" aria-label="Поддержать" on:click={()=>show('support')}><Heart size={17}/> <span>Поддержать</span></button>
    <div class="preferences">
      <button class="icon" aria-label={releaseTitle} title={releaseTitle} on:click={()=>open('releases')}><CloudDownload size={20}/></button>
      <button class="icon theme" aria-label={themeLabel} title={themeLabel} on:click={()=>theme=nextTheme}><svelte:component this={theme.icon} size={20}/></button>
      <button class="icon settings" class:available={updateAvailable} aria-label="Настройки" title={updateAvailable?'Настройки · Доступны обновления':'Настройки'} on:click={()=>show('settings')}><Settings size={20}/></button>
    </div>
    {#if customFrame}
      <div class="window-buttons" role="group" aria-label="Управление окном">
        <button aria-label="Свернуть" title="Свернуть" on:click={()=>win?.minimize().catch(message)}><Minus size={17}/></button>
        <button aria-label={maximizeLabel} title={maximizeLabel} on:click={()=>win?.toggleMaximize().catch(message)}>
          {#if maximized}<Copy size={15}/>{:else}<Square size={15}/>{/if}
        </button>
        <button class="quit" aria-label="Закрыть LTV Drop" title="Закрыть" on:click={()=>win?.close().catch(message)}><X size={18}/></button>
      </div>
    {/if}
  </div>
</header>
<div class="content">
<main class="wrap">
  {#if page==='downloads'}
    <div class="titlebar">
      <div>
        <div class="eyebrow sites">
          {#each sites as site}<span class:active={activeSites.has(site)}>{site}</span>{/each}
        </div>
        <h1>Скачать <em>видео</em></h1>
      </div>
      <div class="location">
        <button class="where" title={'Открыть папку · '+folder} on:click={()=>reveal(folder)}><Folder size={17}/><span dir="rtl">{folder}</span></button>
        <button class="icon" title="Изменить папку" aria-label="Изменить папку" on:click={pick}><FolderCog size={17}/></button>
      </div>
    </div>
    {#if setupError}<div class="error" role="alert">{setupError}</div>{/if}
    <div class="linkbox">
      <Link2 size={21}/>
      <input bind:this={field} value={input} on:input={e=>change(e.currentTarget.value)} on:paste={fromClipboard} on:keydown={e=>{if(e.key==='Enter'){if(ready)add();else if(error)change(input,0)}}} placeholder="Ссылка на видео или несколько ссылок через пробел" aria-label="Ссылки на видео" autocomplete="off" spellcheck="false">
      {#if input}
        <button class="icon" aria-label="Очистить" on:click={()=>{change('');field.focus()}}><X size={18}/></button>
      {/if}
      <button class="soft paste" on:click={paste}><ClipboardPaste size={16}/>Вставить <kbd>Ctrl V</kbd></button>
    </div>
    {#if error}
      <div class="error" role="alert"><TriangleAlert size={18}/><span>{error}</span>
        {#if error.includes('cookies.txt')}<button on:click={()=>show('cookies')}><Cookie size={16}/>Cookies</button>{/if}
        <button on:click={()=>change(input,0)}>Повторить</button>
      </div>
    {/if}
    <div class="panel">
      <div class="art" class:empty={!preview}>
        {#if preview}
          <Poster id={preview.id} thumbnail={preview.thumbnail} large/>
          <div class="shade"></div>
          <div class="picture-label"><span></span>{platform(preview.id)}{#if preview.usedCookies}<Cookie size={14}/>Cookies{/if}</div>
          {#if preview.duration>0}<div class="duration">{time(preview.duration)}</div>{/if}
          <div class="caption"><strong>{preview.title}</strong><span>{preview.author}</span></div>
        {:else if lookup||multi}
          <div class="shade"></div>
          <div class="center">
            {#if lookup}<LoaderCircle class="spin" size={30}/>Получаю данные ролика…{:else}<ListVideo size={34}/>В подборке видео — {entries.ids.length}<small>Качество до выбранного разрешения</small>{/if}
          </div>
        {:else}
          <div class="picture-label"><span></span> LTV DROP</div>
          <div class="caption intro"><strong>Видео появится здесь</strong><span>Вставь ссылку, чтобы увидеть доступное качество</span></div>
        {/if}
      </div>
      <div class="controls">
        <div class="switch" role="group" aria-label="Профиль">
          {#each profiles as p}
            <button aria-pressed={mode===p.id} on:click={()=>profile(p.id)}><svelte:component this={p.icon} size={16}/>{p.name}</button>
          {/each}
        </div>
        <div class="choices">
          {#if mode!=='audio'}
            <label>{multi?'Качество до':'Качество'}
              <span class="select"><select value={actualQuality} on:change={e=>quality=Number(e.currentTarget.value)}>
                <option value={0}>Лучшее</option>
                {#each qs as q}<option value={q}>{qualityLabel(q)}</option>{/each}
              </select><ChevronDown size={16}/></span>
            </label>
          {:else}
            <label>Звуковая дорожка
              <span class="select"><select value={selectedLanguage} on:change={e=>language=e.currentTarget.value} disabled={langs.length<2}>
                {#if !langs.length}<option value="">Оригинал</option>{/if}
                {#each langs as lang}<option value={lang}>{languageName(lang)}</option>{/each}
              </select><ChevronDown size={16}/></span>
            </label>
          {/if}
          <label>Формат
            <span class="select"><select bind:value={ext}>{#each formats[mode] as format}<option value={format} disabled={format==='webm'&&!!preview&&!preview.formats.some(s=>s.ext==='webm'&&s.vcodec!=='none')}>{format.toUpperCase()}</option>{/each}</select><ChevronDown size={16}/></span>
          </label>
        </div>
        <div class="hint" class:warn={planError||plan?.convert}>
          {#if planError}<TriangleAlert size={15}/>{planError}
          {:else if plan}{#if plan.convert}<Clock3 size={15}/>{:else}<Check size={16}/>{/if}{plan.codec}{plan.fps?' · '+Math.round(plan.fps)+' кадр/с':''} · {plan.convert?'Перекодирование':'Без перекодирования'}
          {:else if mode==='edit'}<Clapperboard size={16}/>H.264 + AAC · Для видеоредактора
          {:else if mode==='raw'}<Layers size={16}/>Исходные дорожки без перекодирования
          {:else}<Music2 size={16}/>{ext==='wav'?'PCM · 48 кГц · 16 бит':'Лучший доступный звук'}{/if}
        </div>
        {#if langs.length>1&&mode!=='audio'}
          <label class="lang"><Languages size={16}/>Звук <select value={selectedLanguage} on:change={e=>language=e.currentTarget.value}>{#each langs as lang}<option value={lang}>{languageName(lang)}</option>{/each}</select></label>
        {/if}
        {#if !multi&&mode!=='raw'}
          <div class="cut">
            <label class="toggle"><input type="checkbox" bind:checked={clip}><span></span><Scissors size={15}/>Только фрагмент</label>
            {#if clip}
            <div class="range"><input aria-label="Начало" bind:value={start} maxlength="9">–<input aria-label="Конец" bind:value={end} maxlength="9"></div>
            {/if}
          </div>
          {#if clip}<small class:warn={segmentError}>{segmentError?'Проверь время начала и конца фрагмента.':'Сначала скачается весь ролик, затем сохранится отрезок.'}</small>{/if}
        {/if}
        <button class="primary" disabled={!ready} on:click={add}>
          <ArrowDownToLine size={19}/>{multi?'Скачать все ('+entries.ids.length+')':clip?'Скачать фрагмент':'Скачать'}{#if plan?.bytes}<span>· {plan.convert?'загрузка ':''}≈ {size(plan.bytes)}</span>{/if}
        </button>
      </div>
    </div>
    <section id="queue">
      <div class="section-title"><h2>Очередь <small>{jobs.length}</small></h2>
        <div class="spacer"></div>
        {#if pending||paused}<button on:click={()=>{paused=!paused;pump()}} title="Текущая загрузка завершится">{#if paused}<Play size={15}/> Продолжить{:else}<Pause size={15}/> Пауза очереди{/if}</button>{/if}
        {#if completed}<button on:click={()=>jobs=jobs.filter(j=>!['done','cancelled'].includes(j.state))}>Убрать завершённые</button>{/if}
      </div>
      {#if jobs.length}
      <div class="list">
        {#each jobs as j (j.key)}
          <div class="item">
            <Poster id={j.id} thumbnail={j.thumbnail}/>
            <div class="info"><strong>{j.title}</strong><small>{platform(j.id)} · {j.plan?.label||j.options.ext.toUpperCase()} {#if j.saved} · {size(j.saved.bytes)}{/if}</small>
              {#if j.state==='failed'}<small class="warn">{j.error}</small>{/if}
            </div>
            {#if j.state==='active'&&j.progress}
             <div class="status"><div><span>{j.stop?'Остановка…':j.progress.phase}</span><b>{j.progress.percent.toFixed()}%</b></div>
              <progress max="100" value={j.progress.percent}></progress>
              {#if j.progress.speed}<small>{j.progress.speed.replace('MiB/s','МБ/с').replace('KiB/s','КБ/с')}</small>{/if}
             </div>
            {:else if j.saved}<span class="success"><Check size={16}/>Готово</span>
            {:else if j.state==='wait'}<small>Ожидает</small>
            {:else if j.state==='cancelled'}<small>Отменено</small>{/if}
            <div class="tools">
              {#if j.saved}<button class="icon" aria-label="Показать файл" title="Показать файл" on:click={()=>reveal(j.saved!.path,true)}><FolderOpen size={18}/></button>
              {:else if ['failed','cancelled'].includes(j.state)}
                {#if j.error?.includes('cookies.txt')}<button class="icon" aria-label="Настроить cookies" title="Настроить cookies" on:click={()=>show('cookies')}><Cookie size={17}/></button>{/if}
                <button class="icon" aria-label="Повторить" title="Повторить" on:click={()=>retry(j)}><RotateCcw size={17}/></button>
              {/if}
              {#if j.state==='active'||j.state==='wait'}
                <button class="icon" title="Отменить" aria-label="Отменить" on:click={()=>stop(j)}><Square size={15}/></button>
              {:else}
                <button class="icon" title="Убрать из списка" aria-label="Убрать из списка" on:click={()=>jobs=jobs.filter(i=>i!==j)}><X size={17}/></button>
              {/if}
            </div>
          </div>
        {/each}
      </div>
      {:else}
        <div class="quiet"><ListVideo size={26}/><div><strong>Очередь пуста</strong><small>Добавь несколько ссылок, чтобы скачать видео по порядку.</small></div></div>
      {/if}
    </section>
  {:else}
    <div class="titlebar"><div><div class="eyebrow">LTV DROP</div><h1>История загрузок</h1></div>
      {#if history.length}<button class="soft" on:click={()=>show('clear')}><Trash2 size={16}/>Очистить историю</button>{/if}
    </div>
    {#if history.length}<div class="linkbox"><Search size={18}/><input placeholder="Поиск по названию, площадке или формату" aria-label="Поиск" bind:value={query}></div>{/if}
    {#if found.length}
      <div class="list">
      {#each found as row}
        <div class="item">
          <Poster id={row.id}/>
          <div class="info"><strong>{row.title}</strong><small>{row.label} · {size(row.bytes)} · {new Date(row.date).toLocaleDateString('ru-RU')}</small></div>
          <button class="icon" title="Загрузить ещё раз" aria-label="Загрузить ещё раз" on:click={()=>{page='downloads';change(sourceUrl(row.id),0)}}><Download size={18}/></button>
          <button class="icon" title={row.path} aria-label="Показать файл" on:click={()=>reveal(row.path,true)}><FolderOpen size={18}/></button>
        </div>
      {/each}
      </div>
    {:else}<div class="quiet"><History size={25}/>{query?'Ничего не найдено':'Здесь будут завершённые загрузки'}</div>{/if}
  {/if}
</main>
<footer class="wrap"><span>LTV Drop v{version}</span>
  {#if cookies.enabled}<button class="cookie-indicator" title={cookieSummary} on:click={()=>show('cookies')}><Cookie size={14}/>Cookies по запросу</button>{/if}
  <button title="Открыть сайт" on:click={()=>open('site')}><Globe size={14}/>leadertv.ru</button>
</footer>
</div>
{#if toast}<div class="toast" role="status">{toast}</div>{/if}
<dialog bind:this={dialog} aria-labelledby="modal-heading" on:cancel={e=>{if(updating==='app')e.preventDefault()}}>
  {#if updating!=='app'}<button class="close icon" aria-label="Закрыть" on:click={()=>dialog.close()}><X size={19}/></button>{/if}
  {#if modal==='support'}
    <div class="eyebrow">LEADER TV</div>
    <h2 id="modal-heading">Поддержать на дошик и пиво</h2>
    <p>Спасибо, что пользуешься LTV Drop! Программа бесплатная, а поддержать её можно любым удобным способом.</p>
    <button class="primary" on:click={()=>open('support')}><Heart size={18}/>Поддержать на Boosty <ArrowUpRight size={18}/></button>
    {#if card.length===16}
      <div class="bank"><div><small>Сбер</small><strong>{card.match(/.{4}/g)?.join(' ')}</strong></div><button class="soft" on:click={copyCard} aria-label="Скопировать номер">{#if copied}<Check size={16}/>Скопировано{:else}<Copy size={16}/>Копировать{/if}</button></div>
    {/if}
    <button class="plain" on:click={()=>open('site')}>Наш сайт · leadertv.ru <ArrowUpRight size={16}/></button>
    {#if toast}<small class="note">{toast}</small>{/if}
  {:else if modal==='settings'}
    <div class="eyebrow">LTV DROP · V{version}</div><h2 id="modal-heading">Настройки</h2>
    <div class="switch theme-list" role="group" aria-label="Тема оформления">
      {#each themes as t}
        <button aria-pressed={t.id===theme.id} on:click={()=>theme=t}><svelte:component this={t.icon} size={16}/>{t.label}</button>
      {/each}
    </div>
    {#if native}
      <label class="toggle setting">
        <input type="checkbox" checked={systemFrame} disabled={changingFrame} on:click|preventDefault={()=>setFrame(!systemFrame)}>
        <span></span>Стандартная рамка Windows
      </label>
      {#if frameError}<small class="note warn" role="alert">{frameError}</small>{/if}
    {/if}
    <button class="setting" on:click={pick}><Folder size={20}/><span>Папка загрузок<small>{folder}</small></span><ArrowRight size={16}/></button>
    <label class="toggle setting"><input type="checkbox" bind:checked={keep}><span></span>Сохранять историю на этом компьютере</label>
    {#if native}
      <button class="setting" on:click={()=>show('cookies')}>
        <Cookie size={20}/><span>Авторизация и cookies<small class:cookie-on={cookies.enabled} class:cookie-alert={cookies.warning}>{cookieSummary}</small></span><ArrowRight size={16}/>
      </button>
    {/if}
    <div class="setting update-heading">
      <span>Обновления</span>
      <button disabled={checking||!!updating} on:click={checkUpdates}><RefreshCw class={checking?'spin':''} size={15}/>{checking?'Проверяю…':'Проверить'}</button>
    </div>
    <div class="setting update-row">
      <span>LTV Drop <b>{version}</b>
        <small class:available={!!newApp}>{checking?'Проверяю версию…':newApp?'Доступна версия '+newApp:appChecked?'Установлена последняя версия':'Проверка недоступна'}</small>
      </span>
      {#if newApp&&portable}
        <button class="soft" disabled={!canUpdate} on:click={()=>show('install')}><Download size={16}/>Обновить</button>
      {:else}
        <button class="soft" on:click={()=>open('releases')}>Релиз <ArrowUpRight size={15}/></button>
      {/if}
    </div>
    {#if appNote}<small class="note update-warning" role="status">{appNote}</small>{/if}
    <div class="setting update-row">
      <span>Загрузчик yt-dlp <b>{engine}</b>
        <small class:available={!!newEngine}>{updating==='engine'?'Идёт обновление…':checking?'Проверяю версию…':newEngine?'Доступна версия '+newEngine:engineChecked?'Установлена последняя версия':'Проверка недоступна'}</small>
      </span>
      {#if newEngine||!engineChecked}
        <button class="soft" disabled={!canUpdate||!engine} on:click={updateEngine}><RefreshCw class={updating==='engine'?'spin':''} size={16}/>Обновить</button>
      {:else}<Check class="up-to-date" size={18}/>{/if}
    </div>
    {#if engineNote}<small class="note" role="status">{engineNote}</small>{/if}
    {#if (pending||lookup)&&updateAvailable}<small class="note">Для обновления дождись завершения загрузок.</small>{/if}
    <small class="note">Загружай материалы, на использование которых у тебя есть разрешение.</small>
  {:else if modal==='cookies'}
    <button class="back-link" disabled={cookieBusy} on:click={()=>show('settings')}><ArrowLeft size={15}/>Настройки</button>
    <h2 id="modal-heading">Авторизация и cookies</h2>
    <p class="cookie-intro">Если для видео нужен вход, LTV Drop повторит запрос с твоими cookies только для этой площадки.</p>
    <label class="toggle setting">
      <input type="checkbox" checked={cookies.enabled} disabled={cookieLocked}
        on:click|preventDefault={()=>configureCookies(cookies.enabled?'disable':cookies.sites.length?'enable':'choose')}>
      <span></span>Использовать cookies при необходимости
    </label>
    <label class="toggle setting">
      <input type="checkbox" checked={cookies.remember} disabled={cookieLocked}
        on:click|preventDefault={()=>configureCookies(cookies.remember?'session':'remember')}>
      <span></span>Запоминать на этом ПК
    </label>
    <div class="cookie-file">
      <FileText size={22}/>
      <div>
        <strong>{cookies.warning?'Нужен новый файл':cookies.sites.length?(cookies.remember?'Сохранено на этом ПК':'Только до выхода'):'Файл не выбран'}</strong>
        {#if cookies.sites.length}
          <div class="cookie-sites">{#each cookies.sites as site}<span>{site}</span>{/each}</div>
        {:else}<small>Свой файл cookies.txt в формате Netscape</small>{/if}
      </div>
      {#if cookies.sites.length||cookies.warning}
        <button class="soft" disabled={cookieLocked} on:click={()=>configureCookies('choose')} title="Выбрать свежий cookies.txt"><RefreshCw size={14}/>Обновить</button>
      {/if}
    </div>
    <div class="cookie-privacy"><ShieldCheck size={18}/><small>
      {cookies.remember?'Windows шифрует копию для твоего профиля. Её хватит до окончания сеанса на сайте.':'Программа забудет cookies при выходе.'}
      Не передавай исходный файл другим людям — он может дать доступ к аккаунту.
    </small></div>
    {#if cookieError||cookies.warning}<small class="note update-warning" role="alert">{cookieError||cookies.warning}</small>
    {:else if cookieNotice}<small class="note" role="status">{cookieNotice}</small>{/if}
    {#if cookieLocked&&!cookieBusy}<small class="note">Дождись завершения текущих задач, чтобы изменить настройки.</small>{/if}
    {#if cookies.sites.length||cookies.warning}
      <div class="actions cookie-actions">
        <button class="soft" disabled={cookieLocked} on:click={()=>configureCookies('forget')}><Trash2 size={15}/>Забыть cookies</button>
        <button class="primary" disabled={cookieBusy} on:click={()=>dialog.close()}>Готово</button>
      </div>
    {:else}
      <button class="primary cookie-choose" disabled={cookieLocked} on:click={()=>configureCookies('choose')}><FolderOpen size={18}/>{cookieBusy?'Выбираю файл…':'Выбрать cookies.txt и включить'}</button>
    {/if}
  {:else if modal==='install'}
    <div class="eyebrow">LTV DROP</div>
    <h2 id="modal-heading">Обновить до версии {newApp}?</h2>
    {#if updating==='app'}
      <p role="status">{updateProgress<100?'Скачиваю архив с GitHub · '+updateProgress+'%':'Проверяю подпись и устанавливаю обновление…'}</p>
      <progress max="100" value={updateProgress} aria-label="Загрузка обновления"></progress>
    {:else}
      <p>Программа скачает ZIP с GitHub, проверит подпись и перезапустится. Настройки, история и скачанные видео сохранятся.</p>
      <div class="actions">
        <button class="soft" on:click={()=>show('settings')}>Отмена</button>
        <button class="primary" disabled={!canUpdate} on:click={installApp}>Обновить и перезапустить</button>
      </div>
    {/if}
  {:else}
    <h2 id="modal-heading">{modal==='clear'?'Очистить историю?':'Закрыть LTV Drop?'}</h2>
    <p>{modal==='clear'?'Записи исчезнут из истории. Файлы останутся на диске.':'Текущие загрузки прервутся. Уже сохранённые файлы останутся на диске.'}</p>
    <div class="actions"><button class="soft" on:click={()=>dialog.close()}>Отмена</button>
      <button class="primary" on:click={()=>{if(modal==='clear'){history=[];store('history',[]);query='';dialog.close()}else exit()}}>{modal==='clear'?'Очистить':'Прервать и выйти'}</button>
    </div>
  {/if}
</dialog>
