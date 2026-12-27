import { address, board, failed, titles } from "./shell";
import { Theatre } from "./ui/theatre";

const root = document.querySelector<HTMLElement>("#theatre")!;
const theatre = new Theatre(root, { mode: "full" });
titles(theatre);
const door = board(theatre);
theatre.onPlace = (x) => history.replaceState(null, "", x ? `#${x}` : location.pathname);
Object.assign(window, { theatre });

async function start() {
  // A link names a run, and goes straight to it. Otherwise the way in is the board.
  const named = location.hash.length > 1;
  if (!named) document.body.append(door.node);
  await theatre.warm();
  if (!(await address(theatre))) {
    if (!door.node.isConnected) document.body.append(door.node);
    await theatre.opening(0);
  }
}
start().catch((e: unknown) => {
  door.leave();
  failed(root, e);
});
addEventListener("hashchange", () => void address(theatre));
