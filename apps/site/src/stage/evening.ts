// Last connection: a rainy evening under a curved glass roof. The café puts its chairs up, a flat
// is lit above it, and amber lamps lie on the wet paving.
import type { Snapshot } from "../engine/types";
import { clamp, dice, draw } from "./svg";
import { INK, at, clockFace, dot, f, l, p, rect, setClock, terminal, times, word, type Setting } from "./set";
import { bag, maraLegs } from "./platform";

const FLOOR = 1150;
const sky = `
<defs>
  <linearGradient id="ev-sky" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#151233"/><stop offset=".6" stop-color="#3B2C63"/><stop offset="1" stop-color="#7A4A78"/></linearGradient>
  <linearGradient id="ev-wet" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#3A3160"/><stop offset="1" stop-color="#1C1738"/></linearGradient>
  <linearGradient id="ev-cone" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#FFC766" stop-opacity=".5"/><stop offset="1" stop-color="#FFC766" stop-opacity="0"/></linearGradient>
  <linearGradient id="ev-car" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#FFE2A6"/><stop offset="1" stop-color="#E9A86A"/></linearGradient>
  <linearGradient id="ev-glass" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#2B2452"/><stop offset="1" stop-color="#57447E"/></linearGradient>
</defs>
<rect x="-700" y="-2600" width="4900" height="2310" fill="#151233"/><rect x="-700" y="-300" width="4900" height="1600" fill="url(#ev-sky)"/>
${f("M-700 160C-300 90 0 200 420 130S1200 60 1700 150 2600 90 3100 160 3800 90 4200 150V-300H-700Z", "#1C173C")}`;

const city = `${times(30, (i) => {
  const w = 90 + dice(i, 1) * 90, x = -600 + i * 150, h = 260 + dice(i, 2) * 330;
  return rect(x, 1060 - h, w, h, i % 2 ? "#2A2250" : "#322860", { w: 0 }) + times(10, (j) => dice(i, j, 3) > 0.55 ? rect(x + 14 + (j % 2) * (w / 2 - 6), 1080 - h + Math.floor(j / 2) * 54, 20, 26, dice(i, j) > 0.5 ? "#F2B45E" : "#8D7FE8", { w: 0, a: 0.75 }) : "");
})}${p("M1120 1060V640L1160 560 1200 640V1060Z", "#241D47", 0)}${dot(1160, 552, 6, "#FF8A6A")}`;
const rainBehind = `<g data-rain="0" stroke="#B8B2E8" stroke-width="3" stroke-linecap="round" opacity=".38">${times(90, (i) => { const x = -600 + dice(i, 5) * 4700, y = -300 + dice(i, 6) * 900; return `<path d="M${x.toFixed(0)} ${y.toFixed(0)}l-14 62M${x.toFixed(0)} ${(y + 900).toFixed(0)}l-14 62"/>`; })}</g>`;

/** The curved roof: ribs over glass, on slim columns. */
const rib = (x: number) => `<path d="M${x} 1150V520C${x} 330 ${x + 130} 200 ${x + 330} 150" fill="none" stroke="${INK}" stroke-width="32"/><path d="M${x} 1150V520C${x} 330 ${x + 130} 200 ${x + 330} 150" fill="none" stroke="#6F63A8" stroke-width="22"/><path d="M${x + 5} 1150V520C${x + 5} 340 ${x + 134} 210 ${x + 332} 158" fill="none" stroke="#4B3F80" stroke-width="7"/>${rect(x - 30, 1096, 60, 58, "#6F63A8", { r: 8, w: 5 })}`;
const roof = `
${f("M960 -2600H4200V150C3200 70 2000 70 1330 150 1150 180 1020 270 976 420Z", "#241C48")}
${times(24, (i) => p(`M${1330 + i * 122} ${134 - Math.sin((i / 23) * 3.14) * 46}L${1320 + i * 122}-40H${1424 + i * 122}L${1434 + i * 122} ${134 - Math.sin(((i + 0.86) / 23) * 3.14) * 46}Z`, "url(#ev-glass)", 4))}
${times(24, (i) => f(`M${1344 + i * 122} ${80 - Math.sin((i / 23) * 3.14) * 40}l30-96h16l-30 96Z`, "#C9C0EC", 0.13))}
<path d="M960 1150V520C960 300 1110 190 1330 146 2000 60 3200 60 4200 146" fill="none" stroke="${INK}" stroke-width="34"/><path d="M960 1150V520C960 300 1110 190 1330 146 2000 60 3200 60 4200 146" fill="none" stroke="#7F72C0" stroke-width="22"/><path d="M968 1150V520C968 310 1116 200 1332 156 2000 70 3200 70 4200 156" fill="none" stroke="#4B3F80" stroke-width="7"/>
${rect(930, 1096, 60, 58, "#6F63A8", { r: 8, w: 5 })}${rib(1850)}${rib(3320)}`;
const lamp = (x: number, y: number, deep: number) => `${l(`M${x} 90V${y - 40}`, 5)}${p(`M${x - 46} ${y}C${x - 46} ${y - 40} ${x - 20} ${y - 46} ${x} ${y - 46}S${x + 46} ${y - 40} ${x + 46} ${y}Z`, "#4B3FA8", 5)}${p(`M${x - 24} ${y}a24 18 0 0 0 48 0Z`, "#FFE2A0", 4)}<path d="M${x - 40} ${y + 6}L${x - deep * 0.42} ${y + deep}H${x + deep * 0.42}L${x + 40} ${y + 6}Z" fill="url(#ev-cone)"/>`;

/** The corner house: the café below, Noa's flat above. */
const corner = `
${rect(20, 60, 860, FLOOR - 60, "#5A3B6E", { w: 7 })}${f(`M640 64H876V${FLOOR}H640Z`, "#3A2752", 0.75)}${rect(0, 26, 900, 44, "#3A2752", { w: 6 })}${rect(20, 560, 860, 26, "#8D6AA0", { w: 5 })}
${times(6, (i) => l(`M24 ${120 + i * 74}H876`, 2, "#4A2F5E"))}
${rect(250, 130, 400, 410, "#EFE4F6", { r: 10, w: 6 })}${rect(270, 150, 360, 370, "#F4BE74", { r: 5, w: 5 })}${f("M272 152H628V300L272 236Z", "#FFDF9E", 0.75)}
${rect(500, 180, 100, 80, "#B9DAD6", { r: 5, w: 4 })}${f("M504 254 530 220 552 240 574 214 596 250V256H504Z", "#58AEB0")}${rect(286, 214, 110, 10, "#8F5A3C", { w: 3 })}${times(5, (i) => rect(292 + i * 20, 176 + (i % 2) * 7, 15, 38 - (i % 2) * 7, ["#7C4A86", "#C2552D", "#2F7C86", "#4B3FA8", "#F2C35B"][i]!, { r: 2, w: 3 }))}
${rect(700, 190, 120, 180, "#2B2452", { r: 8, w: 6 })}${l("M760 190V370M700 280H820", 5)}${rect(80, 190, 110, 180, "#2B2452", { r: 8, w: 6 })}${l("M135 190V370M80 280H190", 5)}
${rect(60, 660, 620, 420, "#2B1F4F", { r: 12, w: 7 })}${rect(76, 676, 588, 388, "#A8623F", { r: 6, w: 0 })}${f("M76 676H664V840L76 770Z", "#F2B45E", 0.55)}
${rect(96, 800, 548, 10, "#5B3247", { w: 0 })}${times(8, (i) => rect(116 + i * 34, 764 + (i % 2) * 5, 20, 36 - (i % 2) * 5, ["#E27C45", "#F2C35B", "#58AEB0", "#C9A0D4"][i % 4]!, { r: 4, w: 3 }))}
<g data-chairs="">${times(3, (i) => at(150 + i * 92, 996, l("M-22 0V-66H22V0M-22-34H22", 11) + l("M-22 0V-66H22V0M-22-34H22", 4, "#E9C08F")))}${rect(100, 996, 260, 20, "#E9C08F", { r: 6, w: 5 })}${l("M130 1016V1064M330 1016V1064", 9)}</g>
${rect(720, 690, 130, FLOOR - 690, "#3E2F6B", { r: 8, w: 6 })}${rect(740, 712, 90, 190, "#F2B45E", { r: 6, w: 5 })}${dot(734, 960, 8, "#F2C35B")}<g data-sign="" transform="translate(785 780)">${l("M-26-40L0-62 26-40", 3)}${rect(-38, -40, 76, 44, "#FFF6E4", { r: 5, w: 4 })}${word(0, -11, 20, INK, "Closed")}</g>
${times(9, (i) => p(`M${40 + i * 72} 596H${112 + i * 72}L${120 + i * 72} 690C${104 + i * 72} 714 ${64 + i * 72} 714 ${48 + i * 72} 690Z`, i % 2 ? "#C9C0EC" : "#7A3A6A", 4))}
${rect(690, 604, 170, 54, "#2B1F4F", { r: 10, w: 5 })}${word(775, 642, 32, "#FFD98A", "Café")}
${l("M880 80V1150", 10)}${l("M884 90V1150", 5, "#8D84AD")}`;
const cafeFront = `${rect(40, 1060, 660, 26, "#8D6AA0", { r: 6, w: 6 })}
<g data-laptop="sami.laptop">${p("M556 1044L568 960C569 953 573 950 580 950H672C680 950 683 953 684 960L696 1044Z", "#C9C2DC", 5)}${f("M646 952H672C679 952 681 955 682 961L693 1042H656Z", "#9A90B8", 0.7)}${p("M546 1042H706L702 1053H550Z", "#A79FC4", 4)}<path data-light="" d="M568 950L552 880H700L684 950Z" fill="#E4DEFF" opacity="0"/><circle data-lamp="" cx="688" cy="1036" r="4" fill="#6B6782"/></g>
${f("M96 676H170L110 1060H76V800Z", "#fff", 0.1)}${f("M560 676H590L520 1060H492Z", "#fff", 0.08)}
<g data-drops="" fill="#E9E4FF" opacity=".6">${times(26, (i) => `<ellipse cx="${84 + dice(i, 31) * 570}" cy="${690 + dice(i, 32) * 350}" rx="3" ry="${5 + dice(i, 33) * 6}"/>`)}</g>`;
const flatFront = `<g data-laptop="noa.desktop">${rect(290, 392, 126, 90, "#C9C2DC", { r: 8, w: 5 })}${f("M374 395H407C411 395 413 397 413 401V479H386Z", "#9A90B8", 0.7)}${p("M338 482H366L373 506H331Z", "#A79FC4", 4)}<path data-light="" d="M298 392L286 326H420L408 392Z" fill="#E4DEFF" opacity="0"/><circle data-lamp="" cx="404" cy="472" r="4" fill="#6B6782"/></g>
${rect(238, 518, 424, 28, "#EFE4F6", { r: 6, w: 6 })}<g data-cat="">${p("M560 518C552 486 570 472 592 474 606 462 630 466 636 482 650 488 650 508 642 518Z", "#2E2140", 4)}${p("M620 468 624 452 632 466M636 472 646 458 648 476", "#2E2140", 4)}${l("M626 488h7M640 490h5", 3, "#F2C35B")}${l("M564 516C536 520 530 500 542 492", 8, "#2E2140")}</g>`;

/** The last train: warm windows, an open door, the bicycle. */
const train = `
${f(`M2000 ${FLOOR + 6}H4200V${FLOOR + 110}H1860Z`, "#120E28", 0.45)}
${rect(2010, 420, 1240, 660, "#3E7F8C", { r: 46, w: 7 })}${f("M2900 424H3206C3230 424 3246 440 3246 466V1076H2900Z", "#23525F", 0.75)}${rect(2013, 470, 1234, 22, "#F2C35B", { w: 0 })}${rect(2013, 996, 1234, 50, "#EFE4F6", { w: 0 })}${l("M2014 470H3246M2014 996H3246M2014 1046H3246", 3)}
${rect(2290, 536, 590, 420, INK, { r: 30, w: 0 })}<rect x="2304" y="550" width="562" height="392" rx="22" fill="url(#ev-car)"/>
${rect(2304, 594, 562, 14, "#9C5B45", { w: 0 })}${times(15, (i) => l(`M${2322 + i * 38} 608V634`, 3, "#9C5B45"))}${l("M2304 636H2866", 5, "#9C5B45")}<g data-bags="">${p("M2330 566H2420V610H2330Z", "#4B3FA8", 4)}${p("M2452 572H2510V610H2452Z", "#C2552D", 4)}${p("M2740 560H2830V610H2740Z", "#58AEB0", 4)}</g>
${p("M2330 942V782C2330 760 2342 748 2364 748H2426C2448 748 2460 760 2460 782V942Z", "#7C4A86", 5)}${p("M2712 942V782C2712 760 2724 748 2746 748H2808C2830 748 2842 760 2842 782V942Z", "#7C4A86", 5)}${rect(2340, 742, 112, 30, "#EFE4F6", { r: 8, w: 4 })}${rect(2722, 742, 112, 30, "#EFE4F6", { r: 8, w: 4 })}
${rect(2040, 520, 210, 540, "#5C9BA6", { r: 16, w: 6 })}${rect(2056, 536, 178, 516, "url(#ev-car)", { r: 10, w: 0 })}${l("M2145 536V1052", 6)}
${rect(2930, 540, 280, 300, INK, { r: 26, w: 0 })}${rect(2942, 552, 256, 276, "url(#ev-car)", { r: 18, w: 0 })}${p("M3010 828C3004 770 3030 750 3064 750S3126 770 3120 828Z", "#33496A", 5)}${p("M3064 652C3092 652 3104 672 3102 700 3100 728 3084 746 3064 746S3028 728 3026 700C3024 672 3036 652 3064 652Z", "#D9A98A", 4.4)}${p("M3024 694C3018 650 3044 636 3066 638 3096 640 3110 662 3102 690 3088 678 3060 674 3024 694Z", "#5A4378", 4)}${l("M3040 706h14M3074 706h14", 3.4)}
${times(7, (i) => dot(2120 + i * 172, 1096, 34, "#1C1738", 6) + dot(2120 + i * 172, 1096, 12, "#8D84AD", 4))}
${rect(3250, 470, 1000, 580, "#3E7F8C", { r: 30, w: 7 })}${rect(3253, 996, 1000, 50, "#EFE4F6", { w: 0 })}${rect(3300, 540, 420, 300, "url(#ev-car)", { r: 22, w: 7 })}
${l("M2540 420V396L2600 366M2600 420V396L2540 366M2516 366H2626", 6)}${word(3070, 1034, 26, INK, "Coast line")}<g data-lights="">${dot(2050, 1020, 0, "#FFE2A0")}</g>`;
const trainFront = `${rect(2304, 932, 562, 24, "#EFE4F6", { r: 6, w: 5 })}${f("M2320 552H2396L2330 940H2306V640Z", "#fff", 0.18)}${f("M2800 552H2862V700L2790 940H2740Z", "#fff", 0.12)}
<g data-drops2="" fill="#FFF6E4" opacity=".6">${times(22, (i) => `<ellipse cx="${2316 + dice(i, 41) * 540}" cy="${562 + dice(i, 42) * 360}" rx="3" ry="${5 + dice(i, 43) * 6}"/>`)}</g>
${at(2150, 1040, `<g fill="none" stroke="${INK}" stroke-width="13" stroke-linecap="round"><circle cx="-46" cy="24" r="42"/><circle cx="40" cy="24" r="42"/><path d="M-46 24-14-60 36-52 0 20-46 24M-14-60-24-96M36-52 26-114H58M-40-96H-8"/></g><g fill="none" stroke-width="7" stroke-linecap="round"><g stroke="#EFE4D2"><circle cx="-46" cy="24" r="42"/><circle cx="40" cy="24" r="42"/></g><path stroke="#3A8FD0" d="M-46 24-14-60 36-52 0 20-46 24M-14-60-24-96M36-52 26-114"/><path stroke="${INK}" d="M26-114H58M-40-96H-8"/></g>`)}`;

const pool = (x: number, y: number, w: number, c: string, o: number, n: number) =>
  `<g data-pool="${n}" transform="translate(${x} ${y})" opacity="${o}">${times(6, (i) => { const s = w * (1 - Math.abs(i - 2) * 0.16) * (0.75 + dice(n, i) * 0.4); return `<path d="M${(-s / 2).toFixed(0)} ${i * 26}C${(-s / 4).toFixed(0)} ${i * 26 - 9} ${(s / 4).toFixed(0)} ${i * 26 + 9} ${(s / 2).toFixed(0)} ${i * 26}" stroke="${c}" stroke-width="${13 - i}" stroke-linecap="round" fill="none"/>`; })}</g>`;
const paving = `
${rect(-700, FLOOR + 400, 4900, 2200, "#1C1738", { w: 0 })}${rect(-700, FLOOR - 8, 4900, 420, "url(#ev-wet)", { w: 0 })}${rect(-700, FLOOR - 12, 4900, 18, "#8D84C0", { w: 4 })}
${times(34, (i) => l(`M${-700 + i * 150} ${FLOOR + 10}L${-940 + i * 190} ${FLOOR + 400}`, 2.5, "#292250"))}${l(`M-700 ${FLOOR + 70}H4200M-700 ${FLOOR + 150}H4200M-700 ${FLOOR + 256}H4200`, 2.5, "#292250")}
${pool(380, FLOOR + 40, 480, "#F2B45E", 0.75, 0)}${pool(790, FLOOR + 34, 140, "#F2B45E", 0.6, 1)}${pool(1350, FLOOR + 40, 220, "#FFD98A", 0.8, 2)}${pool(1660, FLOOR + 60, 120, "#8D7FE8", 0.6, 3)}${pool(2600, FLOOR + 40, 520, "#F4B66C", 0.8, 4)}${pool(2140, FLOOR + 38, 180, "#FFD98A", 0.75, 5)}${pool(3080, FLOOR + 44, 240, "#F4B66C", 0.6, 6)}${pool(1300, FLOOR + 120, 90, "#C2552D", 0.5, 7)}
<g data-rings="" fill="none" stroke="#C9C0EC" stroke-width="2.500">${times(9, () => `<ellipse rx="1" ry="1"/>`)}</g>`;
const post = `${rect(1642, 430, 20, 720, "#6F63A8", { w: 5 })}${rect(1622, 1100, 60, 52, "#6F63A8", { r: 6, w: 5 })}<g data-clock="" transform="translate(1652 446) scale(.9)">${clockFace(92, "#FFE9B8")}</g>
${at(1652, 700, `${rect(-104, -70, 208, 130, "#1C1738", { r: 10, w: 6 })}${times(3, (i) => l(`M-84 ${-44 + i * 34}H-10`, 9, i ? "#8D7FE8" : "#F2C35B") + l(`M14 ${-44 + i * 34}H${54 - i * 12}`, 9, i ? "#8D7FE8" : "#F2C35B"))}`)}`;
const stand = `${rect(1220, 250, 800, 14, "#7F72C0", { w: 5 })}${rect(1220, 288, 800, 12, "#7F72C0", { w: 5 })}${times(13, (i) => l(`M${1234 + i * 61} 264L${1264 + i * 61} 288 ${1295 + i * 61} 264`, 6, "#4B3F80"))}${l("M1240 250V170M2000 250V108", 10, "#4B3F80")}`;

const near = `${at(1060, 1330, `${rect(-160, -30, 320, 160, "#2B2452", { r: 18, w: 6 })}${l("M-130 0H130M-130 34H130M-130 68H130", 6, "#4B3F80")}${rect(-150, -60, 300, 34, "#4B3F80", { r: 12, w: 6 })}`)}
${at(3000, 1330, `${p("M-46 130L-60-20H60L46 130Z", "#2B2452", 6)}${p("M-150-10C-130-110 130-110 150-10 120-30 90-30 74-8 50-32 24-32 0-8-24-32-50-32-74-8-90-30-120-30-150-10Z", "#C2552D", 6)}${l("M0-86V-110", 8)}`)}
<g data-rain="1" stroke="#D6D0F4" stroke-width="4" stroke-linecap="round" opacity=".32">${times(16, (i) => { const x = -400 + dice(i, 8) * 1250, y = -300 + dice(i, 9) * 1000; return `<path d="M${x.toFixed(0)} ${y.toFixed(0)}l-20 90M${x.toFixed(0)} ${(y + 1000).toFixed(0)}l-20 90"/>`; })}</g>`;

export function evening(): Setting {
  const main = draw(`${paving}${train}${corner}${post}`);
  const above = draw(`${roof}${stand}${lamp(1340, 380, 640)}${lamp(2160, 330, 600)}${lamp(2950, 330, 520)}${terminal(1190, 410)}${l("M976 420C1060 380 1140 380 1190 396", 7, "#6F63A8")}${terminal(2570, 356)}${terminal(700, 640)}${terminal(668, 116)}`);
  const layers = [
    { far: 0.42, node: draw(sky) }, { far: 0.26, node: draw(city) }, { far: 0.12, node: draw(rainBehind) },
    { far: 0, node: main }, { far: 0, node: above }, { far: -0.2, node: draw(near) },
  ];
  const trainGlass = draw(trainFront), cafeGlass = draw(cafeFront);
  const one = (sel: string) => layers.map((x) => x.node.querySelector(sel)).find(Boolean) as SVGGElement;
  const all = (sel: string) => layers.flatMap((x) => [...x.node.querySelectorAll<SVGGElement>(sel)]);
  const clock = one("[data-clock]"), sign = one("[data-sign]"), pools = all("[data-pool]"), rings = [...one("[data-rings]").children], rain = [one('[data-rain="0"]'), one('[data-rain="1"]')];
  const home = pools.map((x) => x.getAttribute("transform") ?? "");
  return {
    id: "evening", title: "Last connection", size: [3400, 1420], layers,
    box: { x: 1610, y: 130 },
    places: {
      mara: { x: 1310, y: 1012, scale: 1.28, above: 3, front: draw(at(90, 0, maraLegs + bag)) },
      lia: { x: 2590, y: 1000, scale: 1.2, above: 3, mask: `<rect x="2304" y="550" width="562" height="392" rx="22"/>`, front: trainGlass },
      sami: { x: 470, y: 1090, scale: 1.12, above: 3, mask: `<rect x="76" y="676" width="588" height="388"/>`, front: cafeGlass },
      noa: { x: 500, y: 552, scale: 1.0, above: 3, mask: `<rect x="272" y="152" width="356" height="368"/>`, front: draw(flatFront) },
    },
    wires: {
      mara: { wire: "M1420 130C1330 150 1210 260 1190 396", air: "C1190 560 1260 740 1340 866" },
      lia: { wire: "M1800 130C2100 90 2460 180 2570 342", air: "C2620 480 2560 700 2608 864" },
      sami: { wire: "M1420 160C1180 220 900 300 860 470 830 580 760 600 700 626", air: "C640 740 540 820 492 958" },
      noa: { wire: "M1420 110C1200 40 860 20 668 102", air: "C680 220 600 340 518 446" },
    },
    frames: {
      open: [960, 60, 1980, 1150], all: [20, -60, 3300, 1440], mara: [930, 430, 780, 780], lia: [2210, 430, 760, 720],
      sami: [60, 590, 800, 600], noa: [180, 100, 560, 480], service: [1200, -110, 840, 430],
    },
    tick(t: number, _s: Snapshot | undefined) {
      setClock(clock, t + 11_000_000);
      rain[0]!.setAttribute("transform", `translate(${(-((t * 0.2) % 203)).toFixed(1)} ${((t * 0.9) % 900 - 900 + 300).toFixed(1)})`);
      rain[1]!.setAttribute("transform", `translate(${(-((t * 0.31) % 222)).toFixed(1)} ${((t * 1.4) % 1000 - 700).toFixed(1)})`);
      sign.setAttribute("transform", `translate(785 780) rotate(${(Math.sin(t / 620) * 3 * Math.max(0.2, Math.sin(t / 3_100))).toFixed(2)} 0 -62)`);
      // Drawn on twos, like paint: the reflections change twelve times a second, not sixty.
      const k = Math.floor(t / 83);
      pools.forEach((x, i) => x.setAttribute("transform", `${home[i]} skewX(${((dice(i, k) - 0.5) * 5).toFixed(1)}) scale(${(0.94 + dice(i, k, 2) * 0.1).toFixed(3)} 1)`));
      rings.forEach((r, i) => {
        const beat = 900 + i * 130, n = Math.floor(t / beat), a = clamp((t % beat) / beat);
        r.setAttribute("cx", (60 + dice(i, n) * 860).toFixed(0));
        r.setAttribute("cy", (FLOOR + 50 + dice(i, n, 1) * 200).toFixed(0));
        r.setAttribute("rx", (4 + a * 34).toFixed(1));
        r.setAttribute("ry", (2 + a * 11).toFixed(1));
        r.setAttribute("opacity", (0.8 * (1 - a)).toFixed(2));
      });
    },
  };
}
