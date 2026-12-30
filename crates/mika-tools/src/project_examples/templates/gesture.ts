function firstStop(recording: string): number {
  let previous: number | undefined;
  let held = false;
  for (const event of recording.split(" ")) {
    if (event[0] === "U") held = false;
    if (event[0] !== "D") continue;
    if (held) continue;
    held = true;
    const ms = Number(event.slice(1));
    if (previous !== undefined && ms >= previous && ms - previous <= 600) return ms;
    previous = ms;
  }
  return -1;
}

process.argv.slice(2).forEach((s: string, i: number) => console.log(i + "\t" + firstStop(s)));
