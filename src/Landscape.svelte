<script lang="ts">
  export let daytime:boolean;
</script>

<svg class="landscape" viewBox="0 0 960 600" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
<defs>
 <linearGradient id="sky" x2="0" y2="1">
 <stop stop-color="var(--sky-top,#161420)"/><stop offset=".32" stop-color="var(--sky-mid,#672738)"/><stop offset=".63" stop-color="var(--sky-low,#ff553f)"/><stop offset="1" stop-color="var(--sky-base,#9d0b32)"/>
 </linearGradient>
 <radialGradient id="light"><stop stop-color="var(--halo-core,#ff9b61)"/><stop offset=".37" stop-color="var(--halo,#ff573e)" stop-opacity=".85"/><stop offset="1" stop-color="var(--halo-edge,#ee2333)" stop-opacity="0"/></radialGradient>
 <linearGradient id="sun" x2=".12" y2="1"><stop stop-color="var(--sun-top,#ffe4ae)"/><stop offset="1" stop-color="var(--sun-base,#ff754d)"/></linearGradient>
 <linearGradient id="land" x2=".18" y2=".88"><stop stop-color="var(--peak,#3c182d)"/><stop offset="1" stop-color="var(--peak-base,#b93139)"/></linearGradient>
 <linearGradient id="lake" x2=".12" y2="1"><stop stop-color="var(--water,#ff904f)"/><stop offset=".5" stop-color="var(--water-mid,#e72b36)"/><stop offset="1" stop-color="var(--water-deep,#4f1827)"/></linearGradient>
 <path id="pine" d="M0 0l-4 18 2-1-6 14 4-2-8 16 6-4-10 18 8-4-12 21 9-5-14 21 20-6v10h9V86l19 5-12-19 8 4-12-21 8 4L6 41l6 4-8-16 4 2-6-14 2 1z"/>
 <g id="row"><use href="#pine"/><use href="#pine" transform="translate(21 20) scale(.8)"/><use href="#pine" transform="translate(43 -15) scale(1.2)"/><use href="#pine" transform="translate(61 7)"/><use href="#pine" transform="translate(78 -5) scale(1.1)"/><use href="#pine" transform="translate(96 24) scale(.8)"/></g>
 <g id="wood"><use href="#row"/><use href="#row" transform="translate(112 -4) scale(1.08)"/><use href="#row" transform="translate(227 25) scale(.8)"/><use href="#row" x="309"/></g>
 <g id="bird"><path d="M0 0q8 0 13 7 3-7 14-9-9 4-14 14Q6 3 0 0" fill="var(--birds,#281423)"/></g>
 <filter id="grain"><feTurbulence type="fractalNoise" baseFrequency=".85" numOctaves="3" stitchTiles="stitch"/></filter>
</defs>
<path fill="url(#sky)" d="M0 0H960V600H0z"/>
<circle cx="602" cy={daytime?142:210} r="345" fill="url(#light)"/>
<circle cx="602" cy={daytime?142:210} r={daytime?66:106} fill="url(#sun)"/>
{#if daytime}
<g opacity=".8" fill="white">
 <path d="M0 99h93q11-17 33-14 17-28 55-17 14 4 22 17 26-4 36 10l67 5-306 5z"/>
 <path d="M732 108l49-7q13-19 38-15 14-22 38-22 28 0 45 26 20-6 34 8l24-1v12z"/>
</g>
{/if}
<path d="M0 105l360 12-337 5m500 37 437-41v11zM0 65l303 7-303 2zm510 112 309-15-142 12m-167 7 215-3-69 6" fill="var(--wisps,#d34947)" opacity=".52"/>
<path d="M0 212l100 15 74-56 53 27 82-33 86 47 57-23 27 17 42-16 45 38 6-4 68 33 105-80 78 36 94-53 53 13v236H0z" fill="var(--far-ridge,#d44a44)"/>
<path d="M0 210l88 22 68-47 46-9 98-78 24 28 14 2 16 28 16 3 105 85 43-7 47 18 59 11 133-66 37 4 90-74 66 40v225H0Z" fill="url(#land)"/>
<path d="m300 98 24 28 14 2 16 28 16 3 105 85-54-21-46-34-20-4-13-24 1 17-28-30 6 22-21-37-22 15-30 1zm584 32-35 45-48 30 31-13-57 43 58-19z" fill="var(--snow,#fe7c59)"/>
<path d="m300 98-20 50-58 55 21-33-83 42 42-36zm15 64 25 41-15-4 32 40-45-27zm383 98 58-49-33 40-59 32" fill="var(--snow-shade,#aa3b40)"/>
<path d="M0 152l114 88 71 7 102-49 140 74 75 13 61 19 90-9 130-65 41-5 136-101v258H0Z" fill="var(--hills,#652032)"/>
<path d="M0 248l121 32 84-9 111 42 168 17 201-3 121-65 154-72v165l-192 28-514 2L0 315Z" fill="var(--shore,#391728)"/>
<path d="m129 347 737-6-198 50 130 84-573 35 112-90Z" fill="url(#lake)"/>
<path d="M611 346l-175 5 198 6-140 6 69 2-29 5 117 2-125 9 161 2-77-7 74-8-59-5 24-5-55-1 75-8z" fill="var(--reflection,#ffb372)" opacity=".72"/>
<g fill="var(--treeline,#291526)"><use href="#wood" transform="translate(29 246) rotate(10) scale(.74 .8)"/><use href="#wood" transform="translate(280 305) rotate(4) scale(.59 .43)"/><use href="#wood" transform="translate(710 326) rotate(-17) scale(.7 .5)"/><path d="M0 286l78 5 136 33 190 24 146 12-117 18-96 25 392 6 22-33-106-11 149-35 166-32v302H0z"/></g>
<g fill="var(--forest,#151421)"><use href="#wood" transform="translate(3 229) rotate(22) scale(1.1 1.4)"/><use href="#wood" transform="translate(695 383) rotate(-21) scale(1.3 1)"/><path d="M0 309l293 131 315 33 352-132v259H0z"/></g>
<g fill="var(--pines,#0c0e18)"><use href="#wood" transform="translate(2 303) rotate(22) scale(1.8 2.4)"/><use href="#wood" transform="translate(543 505) rotate(-16) scale(1.58 2.6)"/><use href="#pine" transform="translate(896 182) scale(2.4 3.2)"/><use href="#pine" transform="translate(958 120) scale(3.3 4.1)"/><use href="#pine" transform="translate(37 144) scale(3.4 4.7)"/></g>
<use href="#bird" transform="translate(461 119) rotate(14)"/><use href="#bird" transform="translate(510 98) scale(.64)"/><use href="#bird" transform="translate(546 125) rotate(-10) scale(.8)"/><use href="#bird" transform="translate(433 91) scale(.55)"/>
<path filter="url(#grain)" opacity="var(--grain-alpha,.115)" d="M0 0h960v600H0z"/>
</svg>
