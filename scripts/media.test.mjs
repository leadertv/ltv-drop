import {test} from 'node:test';
import assert from 'node:assert/strict';
import {parse, choose, languages, resolutions, seconds, time, qualityLabel} from '../src/media.ts';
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
