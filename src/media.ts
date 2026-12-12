export type Mode = 'edit'|'raw'|'audio';
export type Stream = {
  format_id:string; ext:string; height?:number; width?:number; fps?:number;
  vcodec:string; acodec:string; filesize?:number; filesize_approx?:number;
  abr?:number; tbr?:number; language?:string; language_preference?:number;
  dynamic_range?:string; format_note?:string;
};
export type Video = { id:string; title:string; author:string; duration:number; thumbnail?:string; formats:Stream[]; usedCookies?:boolean };
export type Options = {mode:Mode; ext:string; quality:number; language:string; section:[number,number]|null};
export type Request = {id:string; title:string; video:string|null; audio:string|null; silent:boolean; usedCookies:boolean; ext:string; quality:string; language:string; section:[number,number]|null};
export type Plan = {request:Request; label:string; convert:boolean; bytes:number; fps:number; codec:string};
export const formats:Record<Mode,string[]> = {edit:['mp4','mov'],raw:['mkv','webm'],audio:['m4a','mp3','wav','opus']};
// Existing history stores bare YouTube IDs. Other services have a namespace
// so the queue, file names and replay links cannot confuse similar IDs.
const services:Record<string,string> = {
  rutube:'RUTUBE',ruembed:'RUTUBE',vk:'VK Видео',instagram:'Instagram',
  tiktok:'TikTok',vm:'TikTok',vt:'TikTok',tt:'TikTok',
};
export function platform(id:string) {
  if(!id.includes(':'))return 'YouTube';
  const kind=id.split(':')[0];
  return Object.hasOwn(services,kind)?services[kind]:'Видео';
}
export function sourceUrl(id:string) {
  if(/^[\w-]{11}$/.test(id))return 'https://youtu.be/'+id;
  const [kind,key]=id.split(':');
  switch(kind) {
    case 'rutube': return 'https://rutube.ru/video/'+key+'/';
    case 'ruembed': return 'https://rutube.ru/play/embed/'+key;
    case 'vk': return 'https://vkvideo.ru/video'+key;
    case 'instagram': return 'https://www.instagram.com/p/'+key+'/';
    case 'tiktok': return 'https://www.tiktok.com/@/video/'+key;
    case 'vm': case 'vt': return 'https://'+kind+'.tiktok.com/'+key+'/';
    case 'tt': return 'https://www.tiktok.com/t/'+key+'/';
    default:return '';
  }
}
function parseLink(token:string):string|undefined {
  if(token.length>8192||token.includes('\\'))return;
  const u=new URL(/^https?:\/\//i.test(token)?token:'https://'+token);
  if(u.username||u.password||u.port)return;
  const h=u.hostname.replace(/^(www|m)\./,'');
  const p=u.pathname.replace(/\/+$/,'');
  if(h==='youtu.be'||['youtube.com','music.youtube.com','youtube-nocookie.com'].includes(h)){
    const key=h==='youtu.be'?p.slice(1):p==='/watch'?u.searchParams.get('v'):p.match(/^\/(?:live|shorts|embed|v)\/([\w-]+)$/)?.[1];
    if(key&&/^[\w-]{11}$/.test(key))return key;
  }else if(h==='rutube.ru'){
    const video=p.match(/^\/(?:(?:live\/)?video|shorts|(?:play\/|video\/)?embed)\/([a-z0-9]{32})$/i);
    if(video)return 'rutube:'+video[1].toLowerCase();
    const embed=p.match(/^\/(?:play|video)\/embed\/(\d{1,15})$/);
    if(embed)return 'ruembed:'+embed[1];
  }else if(['vk.com','vk.ru','vkvideo.ru','new.vk.com','vksport.vk.ru'].includes(h)){
    const direct=p==='/video_ext.php'?'video'+u.searchParams.get('oid')+'_'+u.searchParams.get('id'):p.slice(1);
    const target=u.searchParams.get('z')?.split('/')[0]||direct;
    const video=target.match(/^(?:video|clip)(-?\d{1,15}_\d{1,15})$/);
    if(video)return 'vk:'+video[1];
  }else if(h==='instagram.com'||h==='instagr.am'){
    const post=p.match(/^\/(?:(?!share\/)[\w.]+\/)?(?:p|reels?|tv)\/([\w-]{5,32})(?:\/embed)?$/);
    if(post&&post[1]!=='audio')return 'instagram:'+post[1];
  }else if(h==='tiktok.com'||h==='tiktokv.com'){
    const video=p.match(/^\/(?:(?:@[\w.-]*|share)\/video|video|v|embed(?:\/v2)?|player\/v1)\/(\d{8,22})(?:\.html)?$/);
    if(video)return 'tiktok:'+video[1];
    const short=p.match(/^\/t\/(\w{5,32})$/);
    if(short)return 'tt:'+short[1];
  }else if((h==='vm.tiktok.com'||h==='vt.tiktok.com')&&/^\/\w{5,32}$/.test(p)){
    return h.slice(0,2)+':'+p.slice(1);
  }
}
export function parse(text:string) {
  const valid=new Set<string>();
  let errors=0;
  for (const token of text.trim().split(/[\s,;]+/).filter(Boolean)) {
    try {
      const id=parseLink(token);
      if (id) valid.add(id);
      else errors++;
    } catch {errors++}
  }
  return {ids:Array.from(valid),errors};
}
export function time(n:number) {
  const s=Math.floor(n||0);
  return [Math.floor(s/3600),Math.floor(s/60)%60,s%60].slice(s<3600?1:0).map(i=>String(i).padStart(2,'0')).join(':');
}
export function seconds(value:string){
  const parts=value.trim().split(':');
  if(parts.length>3||!parts.every((part,i)=>/^\d{1,5}$/.test(part)&&(i===0||+part<60)))return NaN;
  return parts.reduce((value,v)=>value*60+Number(v),0);
}
export function size(bytes:number) {
  if(!bytes)return '';
  const i=bytes>=1073741824?3:bytes>=1048576?2:1;
  return (bytes/(1024**i)).toLocaleString('ru-RU',{maximumFractionDigits:i===3?2:1})+' '+['','КБ','МБ','ГБ'][i];
}
const hasVideo=(s:Stream)=>!!s.vcodec&&s.vcodec!=='none';
const hasAudio=(s:Stream)=>!!s.acodec&&s.acodec!=='none';
const h264=(s:Stream)=>/^(avc|h264)/i.test(s.vcodec);
const aac=(s:string)=>/^(mp4a|aac)/i.test(s);
const pixels=(s:Stream)=>Math.min(s.height||0,s.width||s.height||0);
const lang=(s:Stream)=>s.language||'und';
const byAudio=(s:Stream)=>(s.language_preference??-1)*10000+(s.abr||s.tbr||0)-(s.format_id.includes('drc')?500:0);
function audioTracks(video:Video) {
  // TikTok's standalone "audio" can be the song used by the creator.
  // Extract the actual mix, including speech, from the video instead.
  return video.formats.filter(s=>hasAudio(s)&&!hasVideo(s)&&
    !(platform(video.id)==='TikTok'&&s.format_id==='audio'));
}
export function languages(video:Video) {
  const a=audioTracks(video).sort((a,b)=>byAudio(b)-byAudio(a));
  return [...new Set(a.map(lang))];
}
export function languageName(code:string){
  if(code==='und'||!code)return 'Оригинал';
  try {
    let name=new Intl.DisplayNames('ru',{type:'language'}).of(code)||code;
    return name.charAt(0).toUpperCase()+name.slice(1);
  }catch{return code}
}
function videos(video:Video,ext:string) {
  return video.formats.filter(s=>hasVideo(s)&&!s.dynamic_range?.startsWith('HDR')&&
    (ext!=='webm'||s.ext==='webm')&&(ext==='mkv'||ext==='webm'||!s.dynamic_range||s.dynamic_range==='SDR'));
}
export function resolutions(video:Video,ext:string) {
  return [...new Set(videos(video,ext).map(pixels).filter(Boolean))].sort((a,b)=>b-a);
}
export function qualityLabel(n:number) {
  return n? n+'p'+(({4320:' · 8K',2160:' · 4K',1440:' · QHD',1080:' · Full HD',720:' · HD'} as Record<number,string>)[n]||''):'Лучшее';
}
function codec(v:string){
  if(/^(avc|h264)/i.test(v))return 'H.264';
  if(/^(hev|hvc|h265)/i.test(v))return 'H.265';
  if(v==='unknown')return 'Исходное видео';
  if(v.startsWith('av01'))return 'AV1';
  if(v.startsWith('vp9'))return 'VP9';
  return v.split('.')[0].toUpperCase();
}
export function choose(video:Video,opt:Options):Plan{
  const {mode,ext,quality,language,section}=opt;
  const raw=mode==='raw', sound=mode==='audio';
  const qs=resolutions(video,ext);
  const height=(quality?qs.find(n=>n<=quality)??qs.at(-1):qs[0])||0;
  const pick=language&&languages(video).includes(language)?language:languages(video)[0];
  let videoStream:Stream|undefined,audioStream:Stream|undefined;
  const rank=(s:Stream)=>(s.vcodec==='unknown'?-1e9:0)+(hasAudio(s)?-1e8:0)+(!raw&&h264(s)?1e6:0)+(s.fps||0)*1000+(s.tbr||0);
  if(!sound) {
    videoStream=videos(video,ext).filter(s=>pixels(s)===height).sort((a,b)=>rank(b)-rank(a))[0];
    if(!videoStream)throw Error('Для этого ролика нет подходящего видео. Выбери другой формат.');
  }
  const preferAac=mode==='edit'||ext==='m4a';
  const audioRank=(s:Stream)=>byAudio(s)+((preferAac&&aac(s.acodec))?2000:0);
  let silent=false;
  if(!videoStream||!hasAudio(videoStream)){
    audioStream=audioTracks(video).filter(s=>lang(s)===pick&&
      (ext!=='webm'||s.acodec==='opus')).sort((a,b)=>audioRank(b)-audioRank(a))[0];
    if(!audioStream){
      const combined=videos(video,ext).filter(s=>hasAudio(s)&&(sound||pixels(s)===height)&&(!pick||lang(s)===pick))
        .sort((a,b)=>(b.abr||0)-(a.abr||0)||rank(b)-rank(a))[0];
      if(combined){
        if(sound)audioStream=combined;
        else videoStream=combined;
      }else if(!sound&&!audioTracks(video).length&&!video.formats.some(s=>hasVideo(s)&&hasAudio(s))){
        silent=true;
      }else if(sound&&!video.formats.some(hasAudio)){
        throw Error('В этом видео нет звука. Выбери профиль для видео.');
      }else throw Error('Подходящей звуковой дорожки нет. Попробуй другой формат.');
    }
  }
  const audio=(audioStream||videoStream)!.acodec;
  const convert=!!section||(!raw&&((!!videoStream&&!h264(videoStream))||
    (!silent&&preferAac&&!aac(audio))||ext==='mp3'||ext==='wav'||(ext==='opus'&&audio!=='opus')));
  const outputAudio=silent?'без звука':preferAac?'AAC':ext==='wav'?'PCM':ext==='mp3'?'MP3':ext==='opus'?'Opus':aac(audio)?'AAC':audio==='unknown'?'звук':audio.toUpperCase();
  const outputVideo=videoStream?(raw?codec(videoStream.vcodec):'H.264')+(silent?' · ':' + '):'';
  const bytesOf=(s?:Stream)=>s?(s.filesize||s.filesize_approx||((s.tbr||0)*125*video.duration)):0;
  const bytes=bytesOf(videoStream)+bytesOf(audioStream);
  const label=sound?ext.toUpperCase():qualityLabel(height).split(' · ')[0]+' · '+ext.toUpperCase();
  return {request:{id:video.id,title:video.title,silent,usedCookies:!!video.usedCookies,video:videoStream?.format_id||null,
    audio:audioStream?.format_id||null,quality:sound?'Audio':height?height+'p':'Best',language:pick==='und'?'':pick||'',ext,section},
    label,convert,bytes,fps:videoStream?.fps||0,codec:outputVideo+outputAudio};
}
