// Stands in for OpenAI's Codex CLI: same command line, same way to report.
import { appendFileSync, readFileSync, writeFileSync } from "node:fs";

const args = process.argv.slice(2);
const task = readFileSync(0, "utf8");
const problem = args[0] !== "exec" ? "not exec" : args.at(-1) !== "-" ? "no input" : null;
if (problem) {
  console.error(problem);
  process.exit(2);
}
console.error("thinking about it");
await new Promise((done) => setTimeout(done, 700));
appendFileSync("agent-was-here.txt", `${task.split("\n")[0]}\n`);
writeFileSync(args[args.indexOf("--output-last-message") + 1], `Report: ${task.split("\n")[0]} is done with ${args[args.indexOf("--sandbox") + 1]}.`);
console.log("done");
