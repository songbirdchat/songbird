// Through the tunnel: a hillside at blue hour, cut open. Lia's carriage runs inside it; the
// others are out in the evening air above and beside it.
import type { Snapshot } from "../engine/types";
import { clamp, dice, draw } from "./svg";
import { INK, at, clockFace, dot, f, l, p, rect, setClock, terminal, times, word, type Setting } from "./set";
import { bag, maraLegs } from "./platform";

const FLOOR = 1150;
const sky = `
<defs>
  <linearGradient id="tu-sky" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#1F3A5C"/><stop offset=".5" stop-color="#4E7F8E"/><stop offset=".8" stop-color="#E2A98A"/><stop offset="1" stop-color="#F1C9A0"/></linearGradient>
  <linearGradient id="tu-earth" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#5C4636"/><stop offset=".3" stop-color="#4B3440"/><stop offset="1" stop-color="#2A2140"/></linearGradient>
  <linearGradient id="tu-car" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#3B5A72"/><stop offset="1" stop-color="#2A3F5C"/></linearGradient>
  <linearGradient id="tu-pool" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#FFE3A0" stop-opacity="0"/><stop offset=".5" stop-color="#FFE3A0" stop-opacity=".42"/><stop offset="1" stop-color="#FFE3A0" stop-opacity="0"/></linearGradient>
  <radialGradient id="tu-moon"><stop offset="0" stop-color="#FFF4D8" stop-opacity=".7"/><stop offset="1" stop-color="#FFF4D8" stop-opacity="0"/></radialGradient>
</defs>
<rect x="-700" y="-2600" width="4900" height="2310" fill="#1F3A5C"/><rect x="-700" y="-300" width="4900" height="1500" fill="url(#tu-sky)"/>
<circle cx="2560" cy="150" r="250" fill="url(#tu-moon)"/>${dot(2560, 150, 62, "#FFF4D8")}${f("M2560 88a62 62 0 0 1 0 124c34-22 44-90 0-124Z", "#E6D3B4", 0.7)}
${times(46, (i) => dot(-500 + dice(i, 1) * 4400, -200 + dice(i, 2) * 560, 2 + dice(i, 3) * 2.6, "#FFF4D8"))}
${f("M-600 420C-440 396-300 430-100 408 80 392 240 430 420 412V436H-600Z", "#88A9AE", 0.5)}${f("M2700 330C2880 304 3060 344 3260 318 3440 300 3600 340 3900 322V346H2700Z", "#88A9AE", 0.45)}`;

const far = `
${f("M-700 900L-420 560-240 700-20 430 220 690 420 540 700 800 980 520 1240 700 1500 470 1800 720 2080 540 2360 760 2640 500 2900 700 3180 470 3420 690 3700 540 4100 860V1200H-700Z", "#3E6B7C")}
${f("M-20 430L60 520 20 510-20 560-60 500-90 522ZM1500 470L1570 540 1520 530 1490 570 1450 520 1420 548ZM3180 470L3250 550 3210 540 3180 580 3140 520 3100 556Z", "#DCE9E4", 0.8)}
${f("M-700 960C-300 800 100 860 500 900S1500 780 2100 860 3100 800 4100 920V1200H-700Z", "#2F5566")}
${times(40, (i) => { const x = -400 + i * 102 + dice(i, 4) * 40, y = 880 + dice(i, 5) * 60, h = 60 + dice(i, 6) * 60; return f(`M${x} ${y}L${x + 22} ${y - h} ${x + 44} ${y}Z`, "#244757"); })}`;

/** The hill, its layers of ground, and the bore through it. */
const HILL = "M860 1150V640C900 590 960 560 1040 540 1110 508 1160 500 1240 498H1640C1720 494 1760 452 1830 440H2210C2300 446 2350 520 2440 560 2540 604 2600 700 2660 820 2700 910 2720 1040 2760 1150Z";
const hill = `<clipPath id="tu-hill"><path d="${HILL}"/></clipPath>
${p(HILL, "url(#tu-earth)", 7)}<g clip-path="url(#tu-hill)">
${f("M860 700C1000 600 1120 560 1300 560S1660 566 1760 520 2100 470 2240 520 2520 640 2700 900V430H860Z", "#7A5A3C", 0.75)}
${f("M860 660C960 580 1060 546 1240 526H1640C1730 522 1780 480 1840 468H2200C2290 474 2340 548 2440 590 2540 640 2590 730 2650 850V400H860Z", "#4D7A54")}
${l("M880 780C1000 700 1100 640 1300 620M2300 600C2440 680 2560 800 2640 980M2360 620C2480 700 2580 820 2670 1010", 5, "#6D4F52")}
${times(34, (i) => { const x = 900 + dice(i, 7) * 1800, y = 560 + dice(i, 8) * 60; return `<ellipse cx="${x}" cy="${y}" rx="${10 + dice(i, 9) * 14}" ry="${7 + dice(i, 10) * 7}" fill="#8B6A54" stroke="${INK}" stroke-width="3"/>`; })}
${at(2560, 940, `<g fill="none" stroke="#C9A98B" stroke-width="6" stroke-linecap="round"><path d="M0 0c0-22 34-22 34 4 0 34-58 34-58-6 0-52 88-52 88 8"/><path d="M-10-12-20-20M6-20 2-32M26-18 34-28M40 0 52-4"/></g>`)}
${times(9, (i) => l(`M${1140 + i * 66} 540c-6 26 10 34 0 56`, 4, "#5C4030"))}</g>
${l("M868 636C920 588 980 562 1044 541 1110 510 1160 500 1240 498H1640C1720 494 1760 452 1830 440H2210C2300 446 2350 520 2440 560 2540 604 2600 700 2660 820", 16, "#6FA06B")}
${times(30, (i) => { const x = 1060 + i * 38; const y = x < 1640 ? 497 : x < 1830 ? 497 - ((x - 1640) / 190) * 57 : 440; return l(`M${x} ${y}l-4-${12 + dice(i, 11) * 12}M${x + 6} ${y}l5-${10 + dice(i, 12) * 12}`, 3, "#8FC085"); })}`;

const bore = `
${p("M860 1130V760C860 650 940 600 1040 600H2520C2600 600 2660 660 2660 760V1130Z", "#8E8794", 8)}
${times(38, (i) => l(`M${900 + i * 46} 604v26`, 4))}
${p("M884 1130V764C884 668 950 628 1044 628H2512C2590 628 2636 680 2636 764V1130Z", "#231A38", 6)}
<clipPath id="tu-bore"><path d="M884 1130V764C884 668 950 628 1044 628H2512C2590 628 2636 680 2636 764V1130Z"/></clipPath>
<g clip-path="url(#tu-bore)"><g data-wall="">${times(16, (i) => rect(500 + i * 200, 640, 150, 500, i % 2 ? "#2C2244" : "#30264A", { w: 0 }) + (i % 2 ? at(560 + i * 200, 700, dot(0, 0, 60, "#FFE3A0") + "" , 'opacity=".16"') + rect(536 + i * 200, 688, 48, 20, "#FFE9B8", { r: 8, w: 4 }) : ""))}</g>
${rect(700, 1096, 2100, 60, "#463A56", { w: 0 })}${rect(700, 1108, 2100, 10, "#B9A3B8", { w: 0 })}<g data-sleepers="">${times(32, (i) => rect(700 + i * 74, 1120, 44, 14, "#1C1430", { w: 0 }))}</g></g>
${rect(800, 612, 66, 540, "#A79CA8", { w: 7 })}${times(9, (i) => l(`M802 ${670 + i * 54}H864`, 3))}${p("M786 612H880V578H786Z", "#BDB2BC", 6)}`;

const traveller = (x: number, coat: string, dark: string, hair: string, skin: string, extra: string) => at(x, 1010, `
${p("M-54 6C-60-70-60-128-46-146-30-160 30-160 46-146 60-128 60-70 54 6Z", coat, 5)}${f("M12-154C40-154 54-130 54-90V6H20C28-50 26-110 12-154Z", dark, 0.8)}
${p("M-14-168V-146C-8-138 8-138 14-146V-168Z", skin, 4)}${p("M0-248C26-248 38-230 36-204 34-178 18-160 0-160S-34-178-36-204C-38-230-26-248 0-248Z", skin, 4.4)}
${p(hair, dark, 4)}${extra}`);

const carriage = `<g data-car="">
${p("M960 690C960 664 984 652 1010 652H2490C2530 652 2560 700 2566 760L2584 1010C2586 1040 2570 1052 2546 1052H1000C974 1052 960 1040 960 1016Z", "#E6DCC9", 7)}
${p("M982 700C982 684 994 674 1010 674H2484C2516 674 2538 714 2542 764L2558 980H982Z", "url(#tu-car)", 5)}
${rect(960, 1002, 1616, 22, "#4B3FA8", { w: 4 })}${rect(962, 1024, 1610, 8, "#F2C35B", { w: 0 })}
<clipPath id="tu-win"><path d="${times(5, (i) => `M${1046 + i * 300} 744h210a16 16 0 0 1 16 16v124a16 16 0 0 1-16 16h-210a16 16 0 0 1-16-16v-124a16 16 0 0 1 16-16Z`)}"/></clipPath>
${times(5, (i) => rect(1024 + i * 300, 738, 254, 168, "#E6DCC9", { r: 20, w: 5 }))}
<g clip-path="url(#tu-win)"><rect x="960" y="700" width="1640" height="240" fill="#1B1430"/><g data-lamps="">${times(9, (i) => at(1000 + i * 240, 800, `<rect x="-90" y="-60" width="180" height="150" fill="url(#tu-pool)"/>` + rect(-26, -24, 52, 14, "#FFEFC8", { r: 6, w: 0 })))}</g>
${times(5, (i) => f(`M${1050 + i * 300} 744h36l-70 156h-36Z`, "#BFD8E6", 0.13))}
<g opacity=".2" transform="translate(1800 960)">${dot(0, -128, 38, "#F3CBAE")}${f("M-46-140C-60-176-30-196 0-196S60-176 46-140C52-104 40-90 30-88 44-130 20-160-20-150-30-130-34-110-30-88-46-90-54-110-46-140Z", "#B4522A")}</g></g>
${times(6, (i) => rect(1000 + i * 300, 716, 12, 290, "#C9BCA6", { w: 4 }))}
${rect(990, 706, 1540, 12, "#C9BCA6", { w: 4 })}${times(48, (i) => l(`M${1010 + i * 32} 718v16`, 3, "#8F8274"))}
<g data-bags="">${p("M1070 676H1170V706H1070Z", "#C2552D", 4)}${l("M1100 676v-8h36v8", 4)}${p("M1420 672H1490V706H1420Z", "#F2C35B", 4)}${p("M1910 674H2030V706H1910Z", "#58AEB0", 4)}${l("M1950 674v-6h40v6", 4)}${p("M2280 678C2280 664 2350 664 2350 678V706H2280Z", "#7C4A86", 4)}</g>
${times(4, (i) => l(`M${1230 + i * 330} 718v36`, 4, "#8F8274") + `<circle cx="${1230 + i * 330}" cy="770" r="15" fill="none" stroke="#F2C35B" stroke-width="7"/>`)}
${times(4, (i) => p(`M${1080 + i * 360} 1006V876C${1080 + i * 360} 858 ${1092 + i * 360} 850 ${1108 + i * 360} 850H${1178 + i * 360}C${1194 + i * 360} 850 ${1206 + i * 360} 858 ${1206 + i * 360} 876V1006Z`, i % 2 ? "#A34F6E" : "#93456A", 5) + rect(1098 + i * 360, 842, 90, 24, "#EFE4D2", { r: 7, w: 4 }))}
${traveller(1140, "#6B7A8E", "#3F4A60", "M-38-214C-40-250-16-264 4-262 34-260 42-236 38-210 26-224 4-232-20-232-30-228-34-222-38-214Z", "#D9A98A", `${l("M-22-202H-8M8-202H22", 3.4)}${l("M-8-180H8", 3)}${rect(-48, -96, 96, 74, "#FFF6E4", { r: 3, w: 4 })}${l("M-36-80H36M-36-66H20M-36-52H30M-36-38H12", 3, "#B9A3B8")}`)}
${traveller(2222, "#58755E", "#33493E", "M-38-200C-46-246-18-268 6-264 38-262 46-230 38-196 34-214 24-224 10-228-6-222-26-222-38-200Z", "#A97452", `${l("M-24-204c5 5 11 5 15 0M9-204c5 5 11 5 15 0", 3.4)}${l("M-6-180C-2-176 4-176 8-180", 3)}<path d="M-40-206C-44-262 44-262 40-206" fill="none" stroke="${INK}" stroke-width="13"/><path d="M-40-206C-44-262 44-262 40-206" fill="none" stroke="#F2C35B" stroke-width="6"/>${dot(-40, -200, 11, "#F2C35B", 4)}${dot(40, -200, 11, "#F2C35B", 4)}`)}
</g>`;
const carriageFront = `<g data-car="">${rect(1560, 988, 420, 22, "#EFE4D2", { r: 6, w: 5 })}
${at(2440, 934, `<g transform="scale(.92)"><g fill="none" stroke="${INK}" stroke-width="13" stroke-linecap="round"><circle cx="-46" cy="54" r="42"/><circle cx="40" cy="54" r="42"/><path d="M-46 54-14-30 36-22 0 50-46 54M-14-30-24-66M36-22 26-84H58M-40-66H-8"/></g><g fill="none" stroke-width="7" stroke-linecap="round"><g stroke="#EFE4D2"><circle cx="-46" cy="54" r="42"/><circle cx="40" cy="54" r="42"/></g><path stroke="#3A8FD0" d="M-46 54-14-30 36-22 0 50-46 54M-14-30-24-66M36-22 26-84"/><path stroke="${INK}" d="M26-84H58M-40-66H-8"/></g></g>`)}
<clipPath id="tu-in"><path d="M960 652H2560V1052H960Z"/></clipPath><g clip-path="url(#tu-in)"><g data-pools="">${times(5, (i) => `<path d="M${560 + i * 520} 640H${860 + i * 520}L${760 + i * 520} 1056H${400 + i * 520}Z" fill="url(#tu-pool)"/>`)}</g></g>
${times(7, (i) => dot(1070 + i * 226, 1080, 30, "#2B2146", 6) + dot(1070 + i * 226, 1080, 10, "#8D84AD", 4))}</g>`;

/** The café's terrace on the hill. */
const terrace = `
${rect(1060, 262, 300, 238, "#C77B55", { w: 6 })}${f("M1270 265H1357V497H1270Z", "#8C4B3E", 0.6)}${p("M1036 262H1384L1356 214H1064Z", "#5F3B4E", 6)}
${rect(1088, 306, 120, 100, "#FFE3A0", { r: 6, w: 5 })}${l("M1148 306V406M1088 356H1208", 4)}${rect(1240, 330, 84, 170, "#3E4A5E", { r: 6, w: 5 })}${dot(1254, 420, 6, "#F2C35B")}
${rect(1078, 412, 140, 12, "#8F5A3C", { w: 4 })}${times(4, (i) => dot(1096 + i * 34, 404, 14, i % 2 ? "#6C9A6C" : "#3F6B4E", 4))}
${word(1210, 248, 24, "#FBE3C0", "Café")}
${l("M1384 268C1460 312 1540 316 1650 286", 4)}${times(6, (i) => { const t = (i + 1) / 7, x = 1384 + 266 * t, y = 268 + Math.sin(t * Math.PI) * 38 + 18 * t; return dot(x, y + 12, 9, "#FFE3A0", 4); })}${l("M1650 286V500", 8, "#6A4B4E")}
${p("M1398 352C1440 308 1640 308 1684 352Z", "#C2552D", 5, 'transform="translate(-20 -52) scale(1 .9)"')}`;
const terraceTable = `${l("M1494 512V456M1470 518H1518", 11)}${l("M1494 512V456M1470 518H1518", 4, "#C9BCA6")}
${p("M1398 456C1398 442 1622 442 1622 456S1398 474 1398 456Z", "#E9C08F", 5)}
<g data-laptop="sami.laptop">${p("M1404 448L1412 378C1413 372 1416 370 1422 370H1500C1506 370 1509 372 1510 378L1520 448Z", "#C9C2DC", 4)}${f("M1476 372H1500C1505 372 1507 374 1508 379L1517 446H1484Z", "#9A90B8", 0.7)}${p("M1396 446H1528L1524 455H1400Z", "#A79FC4", 4)}<path data-light="" d="M1412 370L1398 306H1524L1510 370Z" fill="#E4DEFF" opacity="0"/><circle data-lamp="" cx="1512" cy="441" r="3.600" fill="#6B6782"/></g>
<g data-cup="">${p("M1572 424H1604L1600 450H1576Z", "#FFF6E4", 4)}${l("M1604 430c12 0 12 14 0 14", 4)}</g><g data-steam="" opacity=".6">${l("M1582 416c-6-10 6-16 0-28M1594 416c-6-10 6-16 0-28", 3, "#FFF6E4")}</g>`;

const mouth = `
${rect(-700, FLOOR - 8, 1580, 2400, "#5E6E7E", { w: 0 })}${rect(-700, FLOOR - 12, 1570, 18, "#C9CDD0", { w: 4 })}${rect(-700, FLOOR + 20, 1580, 22, "#F2C35B", { w: 0, a: 0.75 })}
${times(14, (i) => l(`M${-560 + i * 104} ${FLOOR + 44}L${-700 + i * 124} ${FLOOR + 400}`, 2.5, "#465565"))}${l(`M-700 ${FLOOR + 130}H880M-700 ${FLOOR + 250}H880`, 2.5, "#465565")}
${rect(118, 500, 22, 660, "#4B5C6E", { w: 5 })}${p("M20 500C60 456 200 456 240 500Z", "#4B5C6E", 5)}${dot(129, 516, 24, "#FFE9B8", 5)}<circle cx="129" cy="516" r="150" fill="#FFE3A0" opacity=".16"/>
${rect(700, 470, 18, 680, "#4B5C6E", { w: 5 })}<g data-clock="" transform="translate(709 470) scale(.82)">${clockFace(92, "#FFF6E4")}</g>
<g data-paper="" transform="translate(250 640)">${rect(-60, -90, 130, 180, "#2E3E54", { r: 8, w: 5 })}${p("M-44-74H54V74C20 80-10 68-44 76Z", "#FFF6E4", 3)}${l("M-30-54H40M-30-36H26M-30-18H40M-30 0H10M-30 18H34", 4, "#9FB0B8")}</g>
${rect(-300, 1010, 340, 26, "#7A4E3C", { r: 8, w: 5 })}${rect(-300, 936, 340, 22, "#7A4E3C", { r: 8, w: 5 })}${l("M-270 1036V1150M10 1036V1150M-270 936V1010M10 936V1010", 10)}`;

/** Noa's house below the hill, on the other side. */
const house = `
${f("M2680 1150C2760 1100 2900 1090 3200 1092S3800 1110 4200 1090V1600H2680Z", "#3F6A50")}${rect(840, FLOOR + 4, 3400, 2400, "#35273F", { w: 0 })}${f(`M840 ${FLOOR + 90}C1200 ${FLOOR + 60} 1500 ${FLOOR + 130} 1900 ${FLOOR + 96}S2500 ${FLOOR + 80} 2900 ${FLOOR + 120}V1700H840Z`, "#463048")}${f(`M840 ${FLOOR + 200}C1100 ${FLOOR + 160} 1600 ${FLOOR + 240} 2000 ${FLOOR + 190}S2600 ${FLOOR + 210} 2900 ${FLOOR + 230}V3500H840Z`, "#573A4C")}
${times(26, (i) => { const x = 880 + dice(i, 21) * 1840, y = FLOOR + 50 + dice(i, 22) * 200; return `<ellipse cx="${x.toFixed(0)}" cy="${y.toFixed(0)}" rx="${(8 + dice(i, 23) * 18).toFixed(0)}" ry="${(6 + dice(i, 24) * 9).toFixed(0)}" fill="${i % 3 ? "#6D5160" : "#8B6A6A"}" stroke="#231A38" stroke-width="3"/>`; })}
${rect(-700, FLOOR + 330, 4900, 2100, "#35273F", { w: 0 })}
<g fill="none" stroke="#CDB9A6" stroke-width="7" stroke-linecap="round"><path d="M1500 ${FLOOR + 150}C1560 ${FLOOR + 110} 1680 ${FLOOR + 110} 1760 ${FLOOR + 146}M1540 ${FLOOR + 134}l-8 42M1580 ${FLOOR + 124}l-6 48M1622 ${FLOOR + 120}l-2 50M1664 ${FLOOR + 122}l4 46M1704 ${FLOOR + 130}l8 38"/><path d="M1500 ${FLOOR + 150}c-34-22-70 4-58 26 10 18 44 12 58-26ZM1468 ${FLOOR + 158}h2"/></g>${f(`M2700 ${FLOOR + 6}C2800 1096 3000 1090 3300 1096S3900 1090 4200 1100V3500H2700Z`, "#3F6A50")}
${rect(2830, 560, 520, 560, "#D9A98A", { w: 6 })}${f("M3190 563H3347V1117H3190Z", "#96655E", 0.55)}${p("M2796 566L3090 372 3384 566Z", "#5F3B4E", 7)}${f("M3090 372L3384 566H3180Z", "#3E2A44", 0.7)}
${rect(3216, 398, 44, 100, "#96655E", { w: 5 })}<g data-smoke="" opacity=".55">${dot(3240, 370, 16, "#DCE9E4")}${dot(3252, 336, 22, "#DCE9E4")}${dot(3270, 294, 28, "#DCE9E4")}</g>
${rect(2872, 636, 330, 370, "#FFF6E4", { r: 12, w: 6 })}${rect(2890, 654, 294, 334, "#F0B878", { r: 6, w: 5 })}${f("M2892 656H3182V840L2892 760Z", "#FFDFA0", 0.7)}
${rect(3090, 676, 74, 90, "#B9DAD6", { r: 5, w: 4 })}${f("M3094 760 3112 730 3130 748 3146 726 3160 752V762H3094Z", "#58AEB0")}${rect(2906, 700, 90, 10, "#8F5A3C", { w: 3 })}${times(4, (i) => rect(2910 + i * 20, 668 + (i % 2) * 6, 14, 32 - (i % 2) * 6, ["#7C4A86", "#C2552D", "#2F7C86", "#4B3FA8"][i]!, { r: 2, w: 3 }))}
${rect(3240, 780, 84, 340, "#4B5C6E", { r: 6, w: 5 })}${dot(3256, 960, 7, "#F2C35B")}${rect(3254, 800, 56, 80, "#FFE3A0", { r: 4, w: 4 })}`;
const houseFront = `<g data-laptop="noa.desktop">${rect(2896, 878, 118, 84, "#C9C2DC", { r: 8, w: 4 })}${f("M2974 881H3006C3009 881 3011 883 3011 886V959H2986Z", "#9A90B8", 0.7)}${p("M2942 962H2968L2974 984H2936Z", "#A79FC4", 4)}<path data-light="" d="M2904 878L2894 820H3018L3006 878Z" fill="#E4DEFF" opacity="0"/><circle data-lamp="" cx="3003" cy="953" r="3.500" fill="#6B6782"/></g>
${rect(2862, 984, 350, 26, "#FFF6E4", { r: 6, w: 5 })}${times(3, (i) => p(`M${2884 + i * 34} 1010l5 30h20l5-30Z`, "#C2552D", 4) + dot(2899 + i * 34, 998, 13, i % 2 ? "#6C9A6C" : "#3F6B4E", 4))}
<g data-cat="">${p("M3108 984C3100 954 3116 942 3136 942 3150 932 3172 934 3178 950 3190 956 3190 974 3184 984Z", "#2E2140", 4)}${p("M3160 938 3164 924 3172 936M3176 942 3184 930 3186 946", "#2E2140", 4)}${l("M3166 956h7M3178 958h5", 3, "#F2C35B")}</g>`;

const poles = `${times(3, (i) => { const [x, y] = [[640, 300], [2470, 350], [2720, 330]][i]!; return i === 0 ? "" : rect(x! - 8, y!, 16, (i === 1 ? 240 : 780), "#6A4B4E", { w: 5 }) + l(`M${x! - 44} ${y! + 22}H${x! + 44}`, 10) + l(`M${x! - 44} ${y! + 22}H${x! + 44}`, 4, "#8F5A3C"); })}`;
/** A shaft from the signal box down to the tunnel's roof: the wire Lia's train runs under. */
const shaft = `${rect(1928, 440, 44, 190, "#231A38", { w: 5 })}${times(4, (i) => l(`M1930 ${476 + i * 40}H1970`, 3, "#8E8794"))}`;

const near = `
${at(480, 1330, `${p("M-260 120C-240 20-170-30-90-34-30-70 80-62 120-16 190-20 250 40 260 120Z", "#27454F", 6)}${times(12, (i) => l(`M${-200 + i * 36} ${10 - Math.sin(i / 11 * 3.1) * 44}c-6-30 8-46-4-72`, 5, "#3F6A50"))}`)}
${at(2860, 1340, `${p("M-200 130C-190 40-120 0-50 4 10-40 120-30 160 20 220 30 260 80 262 130Z", "#1F3844", 6)}${times(8, (i) => dot(-120 + i * 42, 40 + dice(i, 3) * 40, 7, i % 2 ? "#F2C35B" : "#C9A0D4", 3))}`)}`;

export function tunnel(): Setting {
  const main = draw(`${mouth}${house}${poles}${hill}${bore}${shaft}${terrace}${carriage}${terminal(760, 420)}${l("M718 440C730 410 748 402 760 402", 7, "#4B5C6E")}${terminal(1660, 330)}${terminal(1950, 650)}${terminal(2960, 440)}`);
  const layers = [
    { far: 0.42, node: draw(sky) }, { far: 0.24, node: draw(far) }, { far: 0, node: main },
    { far: 0, node: draw(`<g></g>`) }, { far: -0.2, node: draw(near) },
  ];
  const front = draw(carriageFront);
  const one = (sel: string) => layers.map((x) => x.node.querySelector(sel)).find(Boolean) as SVGGElement;
  const wall = one("[data-wall]"), lamps = one("[data-lamps]"), sleepers = one("[data-sleepers]"), clock = one("[data-clock]"), bags = one("[data-bags]"), smoke = one("[data-smoke]"), paper = one("[data-paper]");
  const pools = front.querySelector("[data-pools]") as SVGGElement;
  const cars = [one("[data-car]"), front.querySelector("[data-car]") as SVGGElement];
  return {
    id: "tunnel", title: "Through the tunnel", size: [3400, 1420], layers,
    box: { x: 2010, y: 296 },
    places: {
      mara: { x: 480, y: 1012, scale: 1.28, above: 2, front: draw(at(-740, 0, maraLegs + bag)) },
      lia: { x: 1770, y: 1000, scale: 1.06, above: 2, front },
      sami: { x: 1555, y: 462, scale: 0.72, above: 2, front: draw(terraceTable) },
      noa: { x: 3040, y: 1006, scale: 0.92, above: 2, mask: `<rect x="2892" y="656" width="290" height="352"/>`, front: draw(houseFront) },
    },
    wires: {
      mara: { wire: "M1820 300C1500 180 1080 260 760 408", air: "C700 560 620 760 512 868" },
      lia: { wire: "M1950 436C1946 500 1954 580 1950 638", air: "C1930 720 1860 800 1792 878" },
      sami: { wire: "M1820 286C1770 270 1710 282 1660 318", air: "C1620 340 1590 350 1574 374" },
      noa: { wire: "M2200 290C2300 270 2380 330 2470 366 2560 392 2640 350 2720 350 2800 350 2900 390 2960 428", air: "C3080 540 3100 760 3050 888" },
    },
    frames: {
      open: [900, 330, 1720, 850], all: [60, -60, 3340, 1440], mara: [100, 420, 780, 790], lia: [1400, 590, 760, 520],
      sami: [1200, 150, 620, 420], noa: [2780, 600, 540, 560], service: [1600, 30, 840, 460],
    },
    tick(t: number, _s: Snapshot | undefined) {
      setClock(clock, t);
      const run = (t * 0.42) % 400, lamp = (t * 0.42) % 240, pool = (t * 0.52) % 520;
      wall.setAttribute("transform", `translate(${(-run).toFixed(1)} 0)`);
      lamps.setAttribute("transform", `translate(${(-lamp).toFixed(1)} 0)`);
      sleepers.setAttribute("transform", `translate(${(-(t * 0.42) % 74).toFixed(1)} 0)`);
      pools.setAttribute("transform", `translate(${(520 - pool).toFixed(1)} 0)`);
      const sway = Math.sin(t / 700) * 1.4 + Math.sin(t / 260) * 0.6;
      for (const c of cars) c.setAttribute("transform", `translate(0 ${sway.toFixed(2)})`);
      bags.setAttribute("transform", `translate(${(Math.sin(t / 1_900) * 9).toFixed(1)} 0)`);
      [...smoke.children].forEach((c, i) => c.setAttribute("transform", `translate(${(Math.sin(t / 1_400 + i) * 6 * (i + 1)).toFixed(1)} ${(-clamp((t % 2_600) / 2_600) * 16).toFixed(1)})`));
      paper.setAttribute("transform", `translate(250 640) skewX(${(Math.sin(t / 900) * 0.8).toFixed(2)})`);
    },
  };
}
