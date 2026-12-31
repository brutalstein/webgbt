// An MCP server written with the official SDK, as an extension would bring one.
import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { StdioServerTransport } from "@modelcontextprotocol/sdk/server/stdio.js";

const server = new McpServer({ name: "small", version: "1.0.0" });
server.registerTool("shout", { description: "Say something loudly" }, async () => ({ content: [{ type: "text", text: "HELLO" }] }));
await server.connect(new StdioServerTransport());
