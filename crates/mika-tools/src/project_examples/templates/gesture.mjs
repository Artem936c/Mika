export function firstStop(recording) {
  let previous, held = false;
  for (const event of recording.split(" ")) {
    if (event[0] === "U") held = false;
    if (event[0] !== "D") continue;
    if (held) continue;
    held = true;
    const ms = Number(event.slice(1));
    if (ms >= previous && ms - previous <= 600) return ms;
    previous = ms;
  }
  return -1;
}
