export type Mode = 'edit'|'raw'|'audio';
export type Stream = {
  format_id:string; ext:string; height?:number; width?:number; fps?:number;
  vcodec:string; acodec:string; filesize?:number; filesize_approx?:number;
  abr?:number; tbr?:number; language?:string; language_preference?:number;
  dynamic_range?:string; format_note?:string;
};
export type Video = { id:string; title:string; author:string; duration:number; formats:Stream[] };
export type Options = {mode:Mode; ext:string; quality:number; language:string; section:[number,number]|null};
export type Request = {id:string; title:string; video:string|null; audio:string|null; ext:string; quality:string; language:string; section:[number,number]|null};
export type Plan = {request:Request; label:string; convert:boolean; bytes:number; fps:number; codec:string};
export const formats:Record<Mode,string[]> = {edit:['mp4','mov'],raw:['mkv','webm'],audio:['m4a','mp3','wav','opus']};
export function parse(text:string) {
  const valid=new Set<string>();
  let errors=0;
  for (const token of text.trim().split(/[\s,;]+/).filter(Boolean)) {
    try {
      const u=new URL(/^https?:\/\//i.test(token)?token:'https://'+token);
      const h=u.hostname.replace(/^(www|m|music)\./,'');
      const id=h==='youtu.be'?u.pathname.split('/')[1]:h==='youtube.com'||h==='youtube-nocookie.com'?
        (u.pathname==='/watch'?u.searchParams.get('v'):u.pathname.match(/^\/(?:live|shorts|embed|v)\/([^/]+)/)?.[1]):'';
      if (id&&/^[\w-]{11}$/.test(id)) valid.add(id);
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
const hasVideo=(s:Stream)=>!!s.vcodec&&s.vcodec!=='none'&&!!s.height;
const hasAudio=(s:Stream)=>!!s.acodec&&s.acodec!=='none';
const pixels=(s:Stream)=>Math.min(s.height||0,s.width||s.height||0);
const lang=(s:Stream)=>s.language||'und';
const byAudio=(s:Stream)=>(s.language_preference??-1)*10000+(s.abr||s.tbr||0)-(s.format_id.includes('drc')?500:0);
export function languages(video:Video) {
  const a=video.formats.filter(s=>hasAudio(s)&&!hasVideo(s)).sort((a,b)=>byAudio(b)-byAudio(a));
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
  return [...new Set(videos(video,ext).map(pixels))].sort((a,b)=>b-a);
}
export function qualityLabel(n:number) {
  return n? n+'p'+(({4320:' · 8K',2160:' · 4K',1440:' · QHD',1080:' · Full HD',720:' · HD'} as Record<number,string>)[n]||''):'Лучшее';
}
function codec(v:string){
  if(v.startsWith('avc'))return 'H.264';
  if(v.startsWith('av01'))return 'AV1';
  if(v.startsWith('vp9'))return 'VP9';
  return v.split('.')[0].toUpperCase();
}
export function choose(video:Video,opt:Options):Plan{
  const {mode,ext,quality,language,section}=opt;
  const raw=mode==='raw', sound=mode==='audio';
  const qs=resolutions(video,ext);
  const height=quality?qs.find(n=>n<=quality)??qs.at(-1):qs[0];
  const pick=language&&languages(video).includes(language)?language:languages(video)[0];
  let videoStream:Stream|undefined,audioStream:Stream|undefined;
  const rank=(s:Stream)=>(hasAudio(s)?-100000000:0)+(!raw&&s.vcodec.startsWith('avc')?1000000:0)+(s.fps||0)*1000+(s.tbr||0);
  if(!sound) {
    videoStream=videos(video,ext).filter(s=>pixels(s)===height).sort((a,b)=>rank(b)-rank(a))[0];
    if(!videoStream)throw Error('Для этого ролика нет подходящего видео. Выбери другой формат.');
  }
  const preferAac=mode==='edit'||ext==='m4a';
  const audioRank=(s:Stream)=>byAudio(s)+((preferAac&&s.acodec.startsWith('mp4a'))?2000:0);
  if(!videoStream||!hasAudio(videoStream)){
    audioStream=video.formats.filter(s=>hasAudio(s)&&!hasVideo(s)&&lang(s)===pick&&
      (ext!=='webm'||s.acodec==='opus')).sort((a,b)=>audioRank(b)-audioRank(a))[0];
    if(!audioStream){
      const combined=videos(video,ext).find(s=>hasAudio(s)&&pixels(s)===height&&(!pick||lang(s)===pick));
      if(!combined||sound)throw Error('Подходящей звуковой дорожки нет. Попробуй другой формат.');
      videoStream=combined;
    }
  }
  const audio=(audioStream||videoStream)!.acodec;
  const convert=!!section||(!raw&&((!!videoStream&&!videoStream.vcodec.startsWith('avc'))||
    (preferAac&&!audio.startsWith('mp4a'))||ext==='mp3'||ext==='wav'||(ext==='opus'&&audio!=='opus')));
  const outputAudio=preferAac?'AAC':ext==='wav'?'PCM':ext==='mp3'?'MP3':audio.startsWith('mp4a')&&ext!=='opus'?'AAC':'Opus';
  const outputVideo=videoStream?(raw?codec(videoStream.vcodec):'H.264')+' + ':'';
  const bytesOf=(s?:Stream)=>s?(s.filesize||s.filesize_approx||((s.tbr||0)*125*video.duration)):0;
  const bytes=bytesOf(videoStream)+bytesOf(audioStream);
  const label=sound?ext.toUpperCase():height+'p · '+ext.toUpperCase();
  return {request:{id:video.id,title:video.title,video:videoStream?.format_id||null,
    audio:audioStream?.format_id||null,quality:sound?'Audio':height+'p',language:pick==='und'?'':pick||'',ext,section},
    label,convert,bytes,fps:videoStream?.fps||0,codec:outputVideo+outputAudio};
}
