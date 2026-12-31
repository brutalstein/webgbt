#!/usr/bin/env python3
"""Generate docs/compatibility.md from providers/*.json. `--check` fails if it is out of date."""
import json
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
TARGET = ROOT / "docs" / "compatibility.md"
VERIFIED = ROOT / "providers" / "verified.json"


def cell(items):
    return "<br>".join(items) if items else "-"


def render():
    order = ["chatgpt", "claude", "gemini", "antigravity", "grok", "mistral", "perplexity", "deepseek", "generic"]
    rows = [json.loads((ROOT / "providers" / f"{name}.json").read_text("utf-8")) for name in order]
    runs = json.loads(VERIFIED.read_text("utf-8"))["runs"]
    out = [
        "# Provider compatibility",
        "",
        "Generated from [`/providers`](../providers) by `scripts/gen_compatibility.py`. Do not edit by hand.",
        "",
        "**Documented** means that the provider's own pages describe it. It does not mean that we ran it. "
        "Real runs are listed separately below.",
        "",
        "| Chat | Official MCP | Plans, as documented | Limits | WebGBT over MCP | Relay (copy and paste) | Read on |",
        "| --- | --- | --- | --- | --- | --- | --- |",
    ]
    for r in rows:
        mcp = r["mcp"]
        plans = cell([f"**{k}:** {v}" for k, v in mcp["plans"].items()])
        name = f"[{r['name']}]({r['url']})" if r["url"] else r["name"]
        out.append(
            f"| {name} | {mcp['status']} | {plans} | {cell(mcp['limits'])} | {mcp['webgbt']} | "
            f"{r['relay']['status']} | {r['checked']} |"
        )
    out += ["", "## Runs on a real provider", ""]
    if runs:
        out += ["| Date | Chat | Plan | Lane | What was shown | Result |", "| --- | --- | --- | --- | --- | --- |"]
        out += [
            f"| {r['date']} | {r['provider']} | {r['plan']} | {r['lane']} | {r['what']} | {r['result']} |" for r in runs
        ]
    else:
        out.append("**None yet.** Everything tested so far used local MCP clients, not a provider's website.")
    out += ["", "## Sources", ""]
    for r in rows:
        if r["sources"]:
            out.append(f"- **{r['name']}:** " + ", ".join(f"<{s}>" for s in r["sources"]))
    return "\n".join(out) + "\n"


if __name__ == "__main__":
    text = render()
    if "--check" in sys.argv:
        if TARGET.read_text("utf-8") != text:
            sys.exit("docs/compatibility.md is out of date: run python3 scripts/gen_compatibility.py")
    else:
        TARGET.write_text(text, "utf-8", newline="\n")
