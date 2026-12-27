// The platform: honey light through an iron canopy, long violet shadows.
import type { Snapshot } from "../engine/types";
import { clamp, dice, draw } from "./svg";
import { INK, at, clockFace, terminal, dot, f, l, p, rect, setClock, times, word, type Setting } from "./set";

const FLOOR = 1150;

const sky = `
<defs>
  <linearGradient id="pl-sky" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#F0A35E"/><stop offset=".45" stop-color="#F9CF97"/><stop offset="1" stop-color="#FDEBCF"/></linearGradient>
  <radialGradient id="pl-sun"><stop offset="0" stop-color="#FFF7DF"/><stop offset=".35" stop-color="#FFE6B0" stop-opacity=".9"/><stop offset="1" stop-color="#FFE0A0" stop-opacity="0"/></radialGradient>
  <linearGradient id="pl-floor" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#E9BE92"/><stop offset="1" stop-color="#C98F72"/></linearGradient>
  <linearGradient id="pl-ray" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#FFF1CC" stop-opacity=".55"/><stop offset="1" stop-color="#FFF1CC" stop-opacity="0"/></linearGradient>
  <linearGradient id="pl-inside" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#5E4C8E"/><stop offset="1" stop-color="#8D6E9C"/></linearGradient>
</defs>
<rect x="-600" y="-200" width="4600" height="1700" fill="url(#pl-sky)"/>
<circle cx="1560" cy="520" r="520" fill="url(#pl-sun)"/>${dot(1560, 520, 74, "#FFF8E4")}
${f("M-600 330C-420 300-300 340-120 316 40 296 120 336 330 322V346H-600Z", "#FFF3DA", 0.7)}
${f("M1900 250C2060 220 2200 262 2380 236 2560 214 2700 262 2920 240V268H1900Z", "#FFF3DA", 0.75)}`;

const town = `
${f("M-600 900V700L-420 640-250 706-60 620 150 720 300 660 520 740 760 660 960 742 1180 690 1400 752 1640 676 1880 748 2100 690 2360 740 2600 670 2900 744 3200 690 3900 760V1000H-600Z", "#E9A673")}
${times(26, (i) => {
  const x = -200 + i * 140, h = 90 + dice(i, 1) * 130, w = 84 + dice(i, 2) * 50;
  const roof = dice(i, 3) > 0.45;
  return f(`M${x} 940V${860 - h}${roof ? `L${x + w / 2} ${822 - h} ${x + w} ${860 - h}` : `H${x + w}`}V940Z`, i % 3 ? "#D98A63" : "#CF7B5C") +
    times(4, (j) => dice(i, j, 5) > 0.4 ? f(`M${x + 14 + (j % 2) * 34} ${886 - h + Math.floor(j / 2) * 40}h16v20h-16Z`, "#FFE3A6", 0.85) : "");
})}
${f("M930 900V560L968 500 1006 560V900Z", "#C46F56")}${f("M948 610h40v44h-40Z", "#FFE3A6")}`;

const passing = `<g data-train="">${at(0, 0, times(4, (i) =>
  at(i * 520, 0, rect(0, 690, 508, 176, i % 2 ? "#6C5BB8" : "#5D4DA8", { r: 22 }) + rect(0, 806, 508, 20, "#F2C35B", { w: 0 }) +
    times(6, (j) => rect(26 + j * 78, 720, 58, 58, "#FFE9BD", { r: 8, w: 3 }) + (dice(i, j) > 0.55 ? f(`M${46 + j * 78} 778c0-22 6-30 14-30s14 8 14 30Z`, "#7A5A8C") : "")) +
    times(4, (j) => dot(70 + j * 122, 874, 18, "#3A2D62", 4)))))}</g>`;

const wires = `${l("M-600 356C-200 392 200 392 640 350 1040 392 1300 392 1600 344 2000 392 2400 392 2760 350 3100 386 3500 386 3900 356", 3, "#6B4A62")}
${l("M-600 388H3900", 3, "#6B4A62")}${times(22, (i) => l(`M${-400 + i * 200} ${372}V388`, 2, "#6B4A62"))}`;

const arch = (x: number, w: number) =>
  l(`M${x} 214C${x + w * 0.22} 118 ${x + w * 0.78} 118 ${x + w} 214`, 14, "#6A4B7E") + l(`M${x} 214C${x + w * 0.22} 118 ${x + w * 0.78} 118 ${x + w} 214`, 6, "#8D6AA0") +
  times(9, (i) => {
    const t = (i + 1) / 10, y = 214 - Math.sin(t * Math.PI) * 72;
    return l(`M${x + w * t} ${y}V60`, 4, "#6A4B7E");
  });
const column = (x: number) =>
  f(`M${x - 8} ${FLOOR + 6}L${x - 330} ${FLOOR + 210}H${x - 250}L${x + 26} ${FLOOR + 6}Z`, "#5B3F86", 0.28) +
  rect(x - 13, 206, 26, FLOOR - 206, "#7D5A94", { w: 5 }) + f(`M${x + 2} 210H${x + 11}V${FLOOR - 4}H${x + 2}Z`, "#4F3772", 0.6) +
  rect(x - 26, FLOOR - 56, 52, 58, "#7D5A94", { r: 6, w: 5 }) + rect(x - 24, 244, 48, 20, "#A98ABB", { r: 5 }) +
  l(`M${x - 13} 300C${x - 40} 292 ${x - 82} 250 ${x - 90} 212M${x + 13} 300C${x + 40} 292 ${x + 82} 250 ${x + 90} 212`, 9, "#6A4B7E") +
  l(`M${x - 48} 262a16 16 0 1 0 1 0M${x + 48} 262a16 16 0 1 0 1 0`, 4, "#6A4B7E");

/** The girder the signal box stands on, between the clock's column and the next one. */
const girder = `
${rect(1520, 330, 1110, 14, "#7D5A94", { w: 5 })}${rect(1520, 372, 1110, 12, "#7D5A94", { w: 5 })}
${times(18, (i) => l(`M${1534 + i * 61} 344L${1564 + i * 61} 372 ${1595 + i * 61} 344`, 6, "#6A4B7E"))}
${l("M1536 384C1540 420 1560 440 1600 384M2614 384C2610 420 2590 440 2550 384", 8, "#6A4B7E")}
${l("M1816 330V60M2144 330V60", 9, "#6A4B7E")}`;

const canopy = `
${f("M-600-2600H3900V64H-600Z", "#8A5E86")}
${times(28, (i) => f(`M${-532 + i * 160}-250H${-380 + i * 160}L${-392 + i * 160}-110H${-520 + i * 160}Z`, "#F6C98C", 0.7) + l(`M${-532 + i * 160}-250H${-380 + i * 160}L${-392 + i * 160}-110H${-520 + i * 160}Z`, 5, "#6A4B7E"))}
${rect(-600, -96, 4500, 16, "#6A4B7E", { w: 5 })}
${times(28, (i) => f(`M${-520 + i * 160}-60H${-392 + i * 160}L${-404 + i * 160} 40H${-508 + i * 160}Z`, "#FFDFA0", 0.85) + l(`M${-520 + i * 160}-60H${-392 + i * 160}L${-404 + i * 160} 40H${-508 + i * 160}Z`, 5, "#6A4B7E"))}
${rect(-600, 52, 4500, 22, "#6A4B7E", { w: 5 })}
${times(8, (i) => arch(-420 + i * 540, 540))}
${rect(-600, 204, 4500, 16, "#7D5A94", { w: 5 })}
${times(56, (i) => f(`M${-600 + i * 80} 220h80l-40 34Z`, i % 2 ? "#C98F7E" : "#8D6AA0") + l(`M${-600 + i * 80} 220l40 34 40-34`, 3))}`;

const rays = times(5, (i) => `<path d="M${520 + i * 470} 230L${640 + i * 470} 230 ${360 + i * 470} ${FLOOR + 120}H${80 + i * 470}Z" fill="url(#pl-ray)" opacity="${0.5 + (i % 2) * 0.22}"/>`);

const floor = `
${f(`M-600 ${FLOOR - 150}H3900V${FLOOR + 20}H-600Z`, "#8A5E74")}
${f(`M-600 ${FLOOR - 64}H3900V${FLOOR - 44}H-600Z`, "#5B3F6B")}${f(`M-600 ${FLOOR - 104}H3900V${FLOOR - 92}H-600Z`, "#B9A3B8")}
${times(46, (i) => rect(-600 + i * 100, FLOOR - 92, 54, 12, "#5B3F6B", { w: 0 }))}
${rect(-600, FLOOR + 380, 4500, 2200, "#C98F72", { w: 0 })}${rect(-600, FLOOR - 8, 4500, 400, "url(#pl-floor)", { w: 0 })}
${rect(-600, FLOOR - 12, 4500, 18, "#FBE3C0", { w: 4 })}
${rect(-600, FLOOR + 20, 4500, 26, "#F2C35B", { w: 0, a: 0.85 })}
${times(60, (i) => dot(-580 + i * 76, FLOOR + 33, 6, "#C98F48"))}
${times(32, (i) => l(`M${-600 + i * 150} ${FLOOR + 46}L${-820 + i * 186} ${FLOOR + 392}`, 2.5, "#B5785F"))}
${l(`M-600 ${FLOOR + 110}H3900M-600 ${FLOOR + 220}H3900`, 2.5, "#B5785F")}`;

/** The café: an awning, a counter, a chalkboard, a pendant lamp. */
const cafe = `
${rect(60, 330, 800, FLOOR - 330, "#B9583E", { w: 5 })}${f(`M560 332H858V${FLOOR}H560Z`, "#7E3440", 0.45)}
${times(9, (i) => l(`M62 ${400 + i * 84}H858`, 2, "#8F3F36"))}
${rect(130, 500, 470, 420, "#3A2A5E", { r: 12, w: 6 })}${rect(142, 512, 446, 396, "#7A5484", { r: 8, w: 0 })}
${f("M142 512H588V640C460 700 300 690 142 648Z", "#F4B66C", 0.35)}
${rect(160, 640, 410, 10, "#3A2A5E", { w: 0 })}${rect(160, 730, 410, 10, "#3A2A5E", { w: 0 })}
${times(7, (i) => rect(178 + i * 54, 600 + (i % 2) * 6, 30, 40 - (i % 2) * 6, ["#E27C45", "#F2C35B", "#58AEB0", "#C9A0D4"][i % 4]!, { r: 5, w: 3 }))}
${times(6, (i) => p(`M${186 + i * 62} 700h36l-5 30h-26Z`, i % 2 ? "#FFF6E4" : "#A99CF2", 3) + l(`M${222 + i * 62} 706c14 0 14 16 0 16`, 3))}
${rect(650, 560, 160, 220, "#2F4A46", { r: 6, w: 6 })}${word(730, 612, 28, "#FBE3C0", "Café")}${l("M676 640H786M676 668H760M676 696H778M676 724H744", 5, "#A9C4B4")}
${rect(40, 430, 840, 34, "#8F3626", { w: 5 })}
${times(12, (i) => p(`M${40 + i * 70} 330H${110 + i * 70}L${116 + i * 70 + (i - 6) * 3} 470C${100 + i * 70 + (i - 6) * 3} 500 ${62 + i * 70 + (i - 6) * 3} 500 ${46 + i * 70 + (i - 6) * 3} 470Z`, i % 2 ? "#FFF6E4" : "#C2552D", 4))}
${at(330, 500, l("M0 0V52", 4) + p("M-34 92C-34 62-16 52 0 52S34 62 34 92Z", "#F2C35B") + f("M-34 94-96 236H96L34 94Z", "#FFF1CC", 0.24))}`;

export const samiLegs = `
${rect(596, 1066, 92, 22, "#8F5A3C", { r: 8, w: 5 })}${l("M612 1088L586 1262M672 1088L698 1262M600 1180H684", 13)}${l("M612 1088L586 1262M672 1088L698 1262M600 1180H684", 5, "#8F5A3C")}
${p("M596 1030H700C716 1032 728 1044 730 1062L742 1206H698L684 1096 622 1094 610 1206H566L574 1062C576 1044 584 1032 596 1030Z", "#33406A", 5)}
${p("M562 1202H614V1236C614 1246 540 1246 540 1236 540 1222 562 1220 562 1202Z", "#EFE3CC", 5)}${p("M696 1202H746C746 1220 772 1222 772 1236S696 1246 696 1236Z", "#EFE3CC", 5)}`;
const cafeTable = `
${f(`M330 ${FLOOR + 118}C330 ${FLOOR + 92} 860 ${FLOOR + 92} 860 ${FLOOR + 118}S330 ${FLOOR + 144} 330 ${FLOOR + 118}Z`, "#5B3F86", 0.3)}
${rect(562, 1016, 26, 240, "#4A3365", { w: 5 })}${p("M500 1262C500 1244 650 1244 650 1262Z", "#4A3365", 5)}
${p("M306 988C306 964 850 964 850 988S306 1024 306 988Z", "#E9C08F", 5)}${p("M306 988C306 1024 850 1024 850 988V1004C850 1040 306 1040 306 1004Z", "#B27A4E", 5)}
<g data-laptop="sami.laptop">${p("M352 976L368 852C370 844 374 840 382 840H516C524 840 528 844 530 852L546 976Z", "#C9C2DC", 5)}${f("M470 842H516C524 842 527 846 529 853L543 973H486Z", "#9A90B8", 0.7)}
<g transform="translate(449 908)" fill="none" stroke="${INK}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path transform="translate(-16 -16) scale(1.35)" d="M12.670 19a2 2 0 0 0 1.420-.590l6.300-6.310a6 6 0 0 0-8.490-8.490L5.600 9.920A2 2 0 0 0 5 11.340V19zM16 8 2 22M17.500 15H9"/></g>
${p("M336 976H562L556 990H342Z", "#A79FC4", 4)}<path data-light="" d="M370 840L344 736H554L528 840Z" fill="#E4DEFF" opacity="0"/></g>
${`<path d="M716 992C716 980 772 980 772 992S716 1004 716 992Z" fill="none" stroke="#A56A3E" stroke-width="4" opacity=".6"/>`}
<g data-cup="">${p("M722 940H782L774 990C772 998 732 998 730 990Z", "#FFF6E4", 4)}${l("M782 950C800 950 800 976 778 976", 5)}${f("M762 942H780L772 988C771 994 758 996 754 996Z", "#CDB994", 0.7)}${f("M726 944C740 952 764 952 778 944Z", "#6B3B2A")}</g>
<g data-steam="" opacity=".7">${l("M740 926C732 912 748 902 740 886M758 926C750 908 768 898 758 878", 4, "#FFF6E4")}</g>`;

const boardAt = [1010, 356] as const;
const board = at(boardAt[0], boardAt[1], `${l("M-130-136V-60M130-136V-60", 7, "#6A4B7E")}
${rect(-176, -64, 352, 190, "#2B1F4F", { r: 14, w: 6 })}${rect(-164, -52, 328, 166, "#3B2E63", { r: 8, w: 0 })}
${word(-84, -20, 22, "#C9C0EC", "Coast line")}${word(108, -20, 22, "#C9C0EC", "Platform")}
${times(3, (i) => l(`M-150 ${10 + i * 32}H-20`, 9, ["#F2C35B", "#8D7FE8", "#8D7FE8"][i]!) + l(`M4 ${10 + i * 32}H38`, 9, "#8D7FE8"))}
<g data-flap="">${rect(66, -4, 84, 100, "#F8E7C6", { r: 8, w: 4 })}<text data-number="" x="108" y="72" font-size="82" font-weight="800" text-anchor="middle" fill="${INK}">6</text>${l("M66 46H150", 3, "#BFA67E")}</g>`);

const bench = `${f(`M700 ${FLOOR + 90}h330l-90 40h-330Z`, "#5B3F86", 0.25)}`;
export const maraLegs = `
${f(`M1190 ${FLOOR + 92}L900 ${FLOOR + 196}H1010L1296 ${FLOOR + 96}Z`, "#5B3F86", 0.32)}
${p("M1146 1006L1156 1206H1204L1216 1040 1236 1206H1286L1296 1006Z", "#3E3468", 5)}${f("M1250 1010H1294L1284 1204H1262Z", "#261C4A", 0.7)}
${p("M1150 1200H1206V1236C1206 1246 1130 1246 1130 1236 1130 1222 1150 1220 1150 1200Z", "#6B3B2A", 5)}${p("M1234 1200H1290C1290 1220 1316 1222 1316 1236S1234 1246 1234 1236Z", "#6B3B2A", 5)}`;
export const bag = `${l("M1128 838C1100 940 1110 960 1118 984", 12, INK)}${l("M1128 838C1100 940 1110 960 1118 984", 6, "#F2C35B")}
${p("M1040 980H1160C1170 980 1174 988 1174 998V1086C1174 1098 1166 1104 1154 1104H1046C1034 1104 1028 1098 1028 1086V998C1028 988 1032 980 1040 980Z", "#F2C35B", 5)}${f("M1130 982H1158C1168 982 1172 990 1172 998V1086C1172 1096 1164 1102 1154 1102H1120Z", "#C98F2E", 0.7)}
${p("M1032 1000H1172V1040C1140 1056 1064 1056 1032 1040Z", "#E2A83B", 4)}${rect(1090, 1034, 24, 26, "#FFF6E4", { r: 5, w: 4 })}
<g data-laptop="mara.laptop">${p("M1052 984V950H1150V984Z", "#C9C2DC", 4)}${l("M1064 964H1138", 3, "#8D84AD")}<circle data-lamp="" cx="1132" cy="958" r="5" fill="#6B6782"/></g>`;

/** Lia's carriage: a big window, and the door with the folded bike. */
const carriage = `
${f(`M1560 ${FLOOR + 6}H2580L2380 ${FLOOR + 130}H1300Z`, "#5B3F86", 0.26)}
${rect(1580, 440, 1000, 640, "#EFE4D2", { r: 40, w: 7 })}${f("M2300 443H2540C2562 443 2577 458 2577 480V1077H2300Z", "#C7AE9E", 0.55)}
${rect(1580, 470, 1000, 26, "#4B3FA8", { w: 0 })}${rect(1583, 1000, 994, 56, "#4B3FA8", { w: 0 })}${rect(1583, 984, 994, 12, "#F2C35B", { w: 0 })}
${l("M1584 470H2576M1584 1000H2576M1584 1056H2576", 3)}
${rect(1650, 540, 560, 420, INK, { r: 30, w: 0 })}<rect x="1664" y="554" width="532" height="392" rx="22" fill="url(#pl-inside)"/>
${rect(1664, 596, 532, 16, "#3E2F6B", { w: 0 })}${times(14, (i) => l(`M${1684 + i * 38} 612V640`, 3, "#3E2F6B"))}${l("M1664 642H2196", 5, "#3E2F6B")}
<g data-bags="">${p("M1700 566H1790V612H1700Z", "#C2552D", 4)}${l("M1728 566V556H1762V566", 4)}${p("M1812 572H1880V612H1812Z", "#58AEB0", 4)}${p("M2080 560H2170V612H2080Z", "#F2C35B", 4)}</g>
${p("M1690 946V782C1690 760 1702 748 1724 748H1786C1808 748 1820 760 1820 782V946Z", "#A34F6E", 5)}${p("M2044 946V782C2044 760 2056 748 2078 748H2140C2162 748 2174 760 2174 782V946Z", "#A34F6E", 5)}
${rect(1700, 742, 112, 30, "#EFE4D2", { r: 8, w: 4 })}${rect(2054, 742, 112, 30, "#EFE4D2", { r: 8, w: 4 })}
${rect(2262, 520, 236, 536, "#D8CBE0", { r: 16, w: 6 })}${rect(2278, 536, 204, 512, "url(#pl-inside)", { r: 10, w: 0 })}${l("M2380 536V1048", 5)}
<g data-bike="">${at(2380, 940, `<g fill="none" stroke="${INK}" stroke-width="13" stroke-linecap="round"><circle cx="-46" cy="54" r="42"/><circle cx="40" cy="54" r="42"/><path d="M-46 54-14-30 36-22 0 50-46 54M-14-30-24-66M36-22 26-84H58M-40-66H-8"/></g><g fill="none" stroke-width="7" stroke-linecap="round"><g stroke="#EFE4D2"><circle cx="-46" cy="54" r="42"/><circle cx="40" cy="54" r="42"/></g><path stroke="#3A8FD0" d="M-46 54-14-30 36-22 0 50-46 54M-14-30-24-66M36-22 26-84"/><path stroke="${INK}" d="M26-84H58M-40-66H-8"/></g>`)}</g>
${times(6, (i) => dot(1690 + i * 160, 1098, 34, "#3A2D62", 6) + dot(1690 + i * 160, 1098, 12, "#8D84AD", 4))}
${l("M1880 440V420L1950 392M1960 440V420L1890 392M1872 392H1968", 6)}
${word(1770, 1040, 26, "#F6F0FF", "Coast line")}`;
const carriageFront = `${rect(1664, 936, 532, 24, "#EFE4D2", { r: 6, w: 5 })}
${f("M1680 556H1760L1690 944H1666V600Z", "#fff", 0.16)}${f("M1790 556H1822L1740 944H1712Z", "#fff", 0.12)}${f("M2150 556H2194V700L2130 944H2084Z", "#fff", 0.1)}`;

/** Noa's flat, across the tracks: a window, a desk, a cat that has better things to do. */
const flat = `
${rect(2680, 300, 700, FLOOR - 300, "#D9A07E", { w: 6 })}${f(`M3160 303H3377V${FLOOR}H3160Z`, "#9A5F6B", 0.45)}
${p("M2650 300H3410L3390 268H2670Z", "#8F3626", 5)}
${times(4, (i) => l(`M2684 ${430 + i * 190}H3376`, 2, "#B9795F"))}
${rect(3210, 380, 120, 160, "#FFE3A6", { r: 8, w: 6 })}${l("M3270 380V540M3210 460H3330", 5)}${rect(3210, 700, 120, 160, "#7A5484", { r: 8, w: 6 })}${l("M3270 700V860M3210 780H3330", 5)}
${rect(2740, 500, 420, 480, "#FFF6E4", { r: 14, w: 7 })}${rect(2762, 522, 376, 436, "#E8B27C", { r: 6, w: 5 })}
${f("M2764 524H3136V956H2764Z", "#F4CD92")}${rect(2980, 560, 130, 100, "#B9DAD6", { r: 6, w: 4 })}${f("M2984 640 3020 600 3050 630 3074 606 3106 646V656H2984Z", "#58AEB0")}
${rect(2780, 566, 120, 12, "#8F5A3C", { w: 3 })}${times(5, (i) => rect(2786 + i * 22, 518 + (i % 3) * 8 + 6, 16, 42 - (i % 3) * 8, ["#7C4A86", "#C2552D", "#2F7C86", "#F2C35B", "#4B3FA8"][i]!, { r: 2, w: 3 }))}
${at(3090, 700, l("M0-80V40", 6, "#8F5A3C") + p("M-40-70 0-120 40-70Z", "#F2C35B", 4) + f("M-40-68-90 90H90L40-68Z", "#FFF6DA", 0.35))}`;
const flatFront = `
<g data-laptop="noa.desktop">${rect(2776, 800, 150, 108, "#C9C2DC", { r: 10, w: 5 })}${f("M2876 803H2916C2920 803 2923 806 2923 810V905H2890Z", "#9A90B8", 0.7)}${p("M2834 908H2868L2876 940H2826Z", "#A79FC4", 4)}<path data-light="" d="M2782 800L2768 716H2938L2920 800Z" fill="#E4DEFF" opacity="0"/><circle data-lamp="" cx="2912" cy="896" r="4" fill="#6B6782"/></g>
${p("M2736 936H3164V962H2736Z", "#8F5A3C", 5)}${rect(2724, 960, 452, 30, "#FFF6E4", { r: 6, w: 6 })}
<g data-cat="">${p("M3040 936C3030 900 3050 884 3076 886 3092 872 3120 876 3126 894 3142 902 3142 924 3134 936Z", "#5A4378", 4)}${p("M3108 880 3112 862 3122 878M3126 884 3136 868 3138 890", "#5A4378", 4)}${l("M3044 934C3016 938 3010 916 3022 908", 9)}${l("M3044 934C3016 938 3010 916 3022 908", 4, "#5A4378")}${l("M3118 904H3126M3130 906H3136", 3, "#F2C35B")}</g>
${times(3, (i) => p(`M${2752 + i * 40} 990l6 34h24l6-34Z`, "#C2552D", 4) + dot(2770 + i * 40, 976, 15, i % 2 ? "#6C9A6C" : "#3F6B4E", 4) + dot(2764 + i * 40, 968, 5, "#F06A5F"))}`;

const poster = at(1440, 620, `${rect(-62, -90, 124, 170, "#FFF6E4", { r: 4, w: 5 })}${f("M-58 76V20C-30-10 0 30 58 0V76Z", "#58AEB0")}${dot(20, -40, 20, "#F2C35B")}${f("M-58 76V44C-20 30 20 60 58 36V76Z", "#2F7C86")}`);
const near = `
${at(690, 1300, `${p("M-120 0H120L104 150H-104Z", "#C2552D", 6)}${f("M40 3H116L102 147H30Z", "#8F3626", 0.8)}${times(9, (i) => `<g transform="translate(${-96 + i * 24} 4) rotate(${-26 + i * 7})">${p("M0 0C-16-40-10-86 0-120 12-86 16-40 0 0Z", i % 2 ? "#3F6B4E" : "#6C9A6C", 4)}</g>`)}`)}
${at(2560, 1290, `${rect(-150, -40, 300, 130, "#5A4378", { r: 16, w: 6 })}${rect(-110, -130, 200, 96, "#C2552D", { r: 14, w: 6 })}${l("M-40-130V-150H20V-130", 7)}${rect(-60, -200, 130, 70, "#F2C35B", { r: 12, w: 6 })}${l("M-150 0H150", 6, "#F2C35B")}`)}`;

export function platform(): Setting {
  const main = draw(`${floor}${rays}${cafe}${flat}${poster}${bench}${carriage}`);
  const station = draw(`${times(5, (i) => column([-60, 940, 1520, 2630, 3480][i]!))}${canopy}${girder}${board}${l("M1506 356C1440 340 1370 344 1330 384", 9, "#6A4B7E")}${terminal(1330, 398)}${terminal(640, 304)}${terminal(1920, 392)}${terminal(2950, 250)}<g data-clock="" transform="translate(1520 372)">${l("M0-160V-90", 9)}${clockFace(92)}</g>
    <g data-gulls="">${times(3, (i) => at(1700 + i * 118, 204, `<g data-gull="${i}">${p("M-24 0C-30-14-14-24 0-22 10-34 26-30 26-20L38-16 26-12C24 2 8 6-6 4Z", "#FFF9EE", 4)}${f("M-24 0C-18-14-4-18 8-12-2 2-14 4-24 0Z", "#B9AEC8")}${dot(18, -22, 2.4, INK)}${l("M-4 4V14M6 4V14", 3, "#E27C45")}</g>`))}</g>
    <g data-paper="" transform="translate(1330 640)">${p("M-34-50H34V50C12 58-12 42-34 50Z", "#FFF6E4", 4)}${l("M-22-32H22M-22-16H14M-22 0H20M-22 16H8", 4, "#B9A3B8")}</g>`);
  const box = draw(`<g transform="translate(1130 188) scale(.0001)"></g>`);
  const layers = [
    { far: 0.42, node: draw(sky) },
    { far: 0.26, node: draw(town) },
    { far: 0.16, node: draw(passing) },
    { far: 0.08, node: draw(wires) },
    { far: 0, node: main },
    { far: 0, node: station },
    { far: 0, node: box },
    { far: -0.22, node: draw(near) },
  ];
  const el = (sel: string) => layers.map((x) => x.node.querySelector(sel)).find(Boolean) as SVGGElement;
  const train = el("[data-train]"), clock = el("[data-clock]"), flap = el("[data-flap]"), number = el("[data-number]"), paper = el("[data-paper]");
  const gulls = [0, 1, 2].map((i) => el(`[data-gull="${i}"]`));
  let moved = -1;

  return {
    id: "platform",
    title: "The platform",
    size: [3400, 1420],
    layers,
    box: { x: 1980, y: 180 },
    places: {
      mara: { x: 1220, y: 1012, scale: 1.28, above: 5, front: draw(maraLegs + bag) },
      lia: { x: 1930, y: 1004, scale: 1.2, above: 5, mask: `<rect x="1664" y="554" width="532" height="392" rx="22"/>`, front: draw(carriageFront) },
      sami: { x: 640, y: 1046, scale: 1.28, above: 5, front: draw(samiLegs + cafeTable) },
      noa: { x: 2990, y: 1010, scale: 1.12, above: 5, mask: `<rect x="2764" y="524" width="372" height="434"/>`, front: draw(flatFront) },
    },
    wires: {
      mara: { wire: "M1800 210C1640 176 1420 200 1330 386", air: "C1370 520 1330 740 1252 868" },
      lia: { wire: "M1920 320C1916 340 1924 360 1920 380", air: "C1880 520 1840 700 1950 862" },
      sami: { wire: "M1790 176C1400 96 900 100 640 292", air: "C780 480 780 740 676 890" },
      noa: { wire: "M2170 176C2440 116 2740 120 2950 238", air: "C2900 420 2880 700 2996 862" },
    },
    frames: {
      open: [1010, 20, 1240, 1220], all: [60, -60, 3340, 1440], mara: [860, 420, 760, 790], lia: [1580, 420, 740, 740],
      sami: [230, 420, 800, 830], noa: [2660, 420, 640, 700], service: [1560, -60, 840, 520],
    },
    tick(t: number, s: Snapshot | undefined) {
      // A train passes in the middle distance, then the line is empty for a while.
      const round = 26_000, k = (t % round) / round;
      train.setAttribute("transform", `translate(${(-2_700 + clamp(k / 0.42) * 7_200).toFixed(1)} 0)`);
      setClock(clock, t);
      // The board turns from 6 to 4 when Mara's news about it is out.
      const news = s?.devices.flatMap((d) => d.messages).find((m) => m.fixture === "platform-4");
      moved = news ? (moved < 0 || moved > news.sent ? news.sent : moved) : -1;
      const flip = moved < 0 ? 0 : clamp((t - moved) / 520);
      number.textContent = flip > 0.5 ? "4" : "6";
      const squash = flip > 0 && flip < 1 ? Math.abs(Math.cos(flip * Math.PI * 3)) : 1;
      flap.setAttribute("transform", `translate(0 ${(46 * (1 - squash)).toFixed(1)}) scale(1 ${Math.max(0.04, squash).toFixed(3)})`);
      const gust = Math.max(0, Math.sin(t / 2_300)) * Math.sin(t / 95);
      paper.setAttribute("transform", `translate(1330 640) rotate(${(gust * 2.6).toFixed(2)} 0 -50) skewX(${(gust * 5).toFixed(2)})`);
      gulls.forEach((g, i) => {
        const beat = 5_200 + i * 1_300, d = (t % beat) / beat;
        const hop = d < 0.07 ? Math.sin((d / 0.07) * Math.PI) * 14 : 0;
        const side = dice(i, Math.floor(t / beat)) > 0.5 ? 1 : -1;
        g.setAttribute("transform", `translate(0 ${(-hop).toFixed(1)}) scale(${side} 1)`);
      });
    },
  };
}
