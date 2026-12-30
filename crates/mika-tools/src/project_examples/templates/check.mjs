import { firstStop } from "./gesture.mjs";
process.argv.slice(2).forEach((s, i) => console.log(i + "\t" + firstStop(s)));
