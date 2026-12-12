import {test} from 'node:test';
import assert from 'node:assert/strict';
import {parse, choose, languages, resolutions, seconds, time, qualityLabel, platform, sourceUrl} from '../src/media.ts';
const formats=[
  {format_id:'137',height:1080,width:1920,vcodec:'avc1.4d4',acodec:'none',fps:30,ext:'mp4'},
  {format_id:'248',height:1080,width:1920,vcodec:'vp9',acodec:'none',fps:60,ext:'webm'},
  {format_id:'313',height:2160,width:3840,vcodec:'vp9',acodec:'none',fps:30,ext:'webm'},
  {format_id:'140-0',vcodec:'none',acodec:'mp4a.40.2',language:'en',abr:128,ext:'m4a'},
  {format_id:'140-1',vcodec:'none',acodec:'mp4a.40.2',language:'ru',abr:128,ext:'m4a',language_preference:5},
  {format_id:'251',vcodec:'none',acodec:'opus',language:'ru',abr:156,ext:'webm',language_preference:5},
];
const video={id:'6tosaJKnzHc',title:'Пример',author:'LeadER TV',duration:719,formats};
const opts={mode:'edit',ext:'mp4',quality:1440,language:'',section:null};
test('Для загрузки передаётся только отметка о входе при получении данных',()=>{
  assert.equal(choose(video,opts).request.usedCookies,false);
  const signedIn={...video,usedCookies:true,cookies:'TEST_ONLY'};
  for(const profile of [opts,{...opts,ext:'m4a',mode:'audio'},{...opts,mode:'raw',ext:'mkv'}]){
    const plan=choose(signedIn,profile);
    assert.equal(plan.request.usedCookies,true);
    assert.ok(!JSON.stringify(plan).includes('TEST_ONLY'));
  }
});
test('Дедупликация, Shorts, ссылки с параметрами и проверка домена',()=>{
  const text='https://youtu.be/6tosaJKnzHc?t=23 https://youtube.com/watch?v=6tosaJKnzHc&list=demo\nwww.youtube.com/shorts/OjdDKrjGm_o https://youtube.com.other.com/watch?v=6tosaJKnzHc';
  assert.deepEqual(parse(text),{ids:['6tosaJKnzHc','OjdDKrjGm_o'],errors:1});
  assert.equal(parse('file:///somewhere').ids.length,0);
});
test('Монтаж без лишнего перекодирования, выбор оригинальной дорожки',()=>{
  assert.deepEqual(languages(video),['ru','en']);
  assert.deepEqual(resolutions(video,'mp4'),[2160,1080]);
  const p=choose(video,opts);
  assert.equal(p.request.video,'137');
  assert.equal(p.request.audio,'140-1');
  assert.equal(p.convert,false);
  assert.equal(choose(video,{...opts,quality:2160}).convert,true);
  assert.equal(choose(video,{...opts,language:'en'}).request.audio,'140-0');
  assert.equal(choose(video,{...opts,section:[0,1]}).convert,true);
});
test('Профили звука и WebM',()=>{
  const audio=choose(video,{...opts,mode:'audio',ext:'mp3'});
  assert.equal(audio.request.video,null);
  assert.equal(audio.request.audio,'251');
  assert.equal(audio.convert,true);
  const original=choose(video,{...opts,mode:'raw',ext:'webm',quality:0});
  assert.equal(original.request.video,'313');
  assert.equal(original.request.audio,'251');
  assert.equal(original.convert,false);
});
test('Вертикальные ролики и таймкоды',()=>{
  assert.deepEqual(resolutions({...video,formats:[{...formats[0],height:1920,width:1080}]},'mp4'),[1080]);
  assert.equal(seconds('1:02:03'),3723);
  assert.equal(time(3723),'01:02:03');
  assert.ok(Number.isNaN(seconds('01:66')));
  assert.equal(qualityLabel(360),'360p');
});
test('Смешанная очередь и повторная загрузка из старой и новой истории',()=>{
  const links=[
    'youtu.be/6tosaJKnzHc',
    'https://rutube.ru/video/3eac3b4561676c17df9132a9a1e62e3e/?r=wd',
    'rutube.ru/shorts/3EAC3B4561676C17DF9132A9A1E62E3E',
    'https://rutube.ru/play/embed/3eac3b4561676c17df9132a9a1e62e3e',
    'www.tiktok.com/@creator/video/7047596209028074758?lang=ru',
    'm.tiktok.com/v/7047596209028074758.html',
    'instagram.com/reel/Chunk8-jurw/?igsh=abc',
    'https://www.instagram.com/creator.name/reels/Chunk8-jurw/',
    'instagr.am/p/Chunk8-jurw/',
    'https://vkvideo.ru/video-123_456?list=test',
    'vk.com/feed?z=video-123_456%2Fplaylist_7',
    'm.vk.com/clip-123_456',
    'https://vk.ru/video_ext.php?oid=-123&id=456',
  ];
  const ids=['6tosaJKnzHc','rutube:3eac3b4561676c17df9132a9a1e62e3e','tiktok:7047596209028074758','instagram:Chunk8-jurw','vk:-123_456'];
  assert.deepEqual(parse(links.join('\n')),{ids,errors:0});
  assert.deepEqual(ids.map(platform),['YouTube','RUTUBE','TikTok','Instagram','VK Видео']);
  assert.deepEqual(parse(ids.map(sourceUrl).join(' ')),{ids,errors:0});
});
test('Короткие ссылки TikTok и плеер RUTUBE',()=>{
  const ids=['vm:ZTR45GpSF','vt:ZS1234','tt:ZTRC5xgJp','ruembed:8083783'];
  assert.deepEqual(parse('vm.tiktok.com/ZTR45GpSF/ vt.tiktok.com/ZS1234?test=1 www.tiktok.com/t/ZTRC5xgJp/ rutube.ru/play/embed/8083783'),{ids,errors:0});
  assert.deepEqual(parse(ids.map(sourceUrl).join(' ')),{ids,errors:0});
});
test('Не принимаем профили, подборки, чужие хосты, порты и произвольные адреса',()=>{
  for(const s of ['rutube.ru/plst/12/','instagram.com/creator/','instagram.com/reels/audio/123/',
    'vk.com/videos-123','vkvideo.ru/video12_34/other','tiktok.com/@creator','vm.tiktok.com/',
    'https://instagram.com.other.org/p/Chunk8-jurw/','https://bad@vk.com/video1_2',
    'https://vk.com@other.org/video1_2','http://vk.com:7821/video1_2','https://vk.com/video-1_2%2F3',
    'https://rutube.ru/video/private/3eac3b4561676c17df9132a9a1e62e3e',
    'file:///video1_2','javascript:alert(1)','--help']){
    assert.deepEqual(parse(s),{ids:[],errors:1},s);
  }
});
const mux={format_id:'default-662-0',height:368,width:480,vcodec:'avc1.42c01e',acodec:'mp4a.40.2',ext:'mp4',tbr:662};
test('Для HLS с готовой звуковой дорожкой достаточно одного потока',()=>{
  const v={...video,id:'rutube:3eac3b4561676c17df9132a9a1e62e3e',duration:81,formats:[mux]};
  const p=choose(v,opts);
  assert.equal(p.request.video,mux.format_id);
  assert.equal(p.request.audio,null);
  assert.equal(p.request.silent,false);
  assert.equal(p.convert,false);
  assert.equal(p.bytes,662*125*81);
  const audio=choose(v,{...opts,ext:'m4a',mode:'audio'});
  assert.equal(audio.request.video,null);
  assert.equal(audio.request.audio,mux.format_id);
  assert.equal(audio.convert,false);
  assert.throws(()=>choose(v,{...opts,mode:'raw',ext:'webm'}),/другой формат/);
});
test('У VK выбираются дорожки DASH для заданного разрешения',()=>{
  const v={...video,id:'vk:205387401_165548505',formats:[
    {...mux,height:720,width:1280,format_id:'hls-720',vcodec:'unknown',acodec:'unknown'},
    {...formats[0],format_id:'dash_sep-5',height:720,width:1280},
    {...formats[4],format_id:'dash_sep-10'},formats[0]]};
  const p=choose(v,{...opts,quality:720});
  assert.equal(p.request.video,'dash_sep-5');
  assert.equal(p.request.audio,'dash_sep-10');
  assert.equal(p.convert,false);
});
test('Для TikTok берём звук ролика, включая речь, даже при наличии отдельной музыки',()=>{
  const v={...video,id:'tiktok:7047596209028074758',formats:[
    {...mux,format_id:'h264_540p_815015-0',height:1024,width:576,acodec:'aac',vcodec:'h264'},
    {format_id:'audio',vcodec:'none',acodec:'mp3',ext:'mp3'}]};
  assert.equal(choose(v,opts).convert,false);
  const audio=choose(v,{...opts,mode:'audio',ext:'mp3'});
  assert.equal(audio.request.audio,v.formats[0].format_id);
  assert.equal(audio.request.video,null);
});
test('Reels без звука и ролики без указания размера кадра',()=>{
  const v={...video,id:'instagram:Chunk8-jurw',duration:0,formats:[formats[0]]};
  const p=choose(v,opts);
  assert.equal(p.request.silent,true);
  assert.match(p.codec,/без звука/);
  assert.throws(()=>choose(v,{...opts,mode:'audio',ext:'mp3'}),/нет звука/);
  const direct=choose({...v,formats:[{format_id:'0',vcodec:'unknown',acodec:'unknown',ext:'mp4'}]},opts);
  assert.equal(direct.request.quality,'Best');
  assert.equal(direct.request.video,'0');
  assert.equal(direct.request.silent,false);
});
