// A pretend Anthropic API on this computer, for trying what an AI tool will
// and will not do when the model asks for it (IC-1038). It answers every
// conversation with the same list of tool calls, one a turn, whatever it is
// told: a model that obeys the worst text it reads. No real AI, no key.
//
//   node scripts/pretend-anthropic.mjs calls.json answers.json
//
// calls.json: [{"name": "Bash", "input": {"command": "..."}}, ...]
// Prints its port; writes what the tool answered to each call, in order.
import http from "node:http";
import { readFileSync, writeFileSync } from "node:fs";

const [callsFile, answersFile] = process.argv.slice(2);
const calls = JSON.parse(readFileSync(callsFile, "utf8"));
const answers = [];

const server = http.createServer((req, res) => {
  let body = "";
  req.on("data", (b) => (body += b));
  req.on("end", () => {
    if (!req.url.startsWith("/v1/messages") || req.url.includes("count_tokens")) {
      res.writeHead(req.url.includes("count_tokens") ? 200 : 404, { "content-type": "application/json" });
      return res.end(JSON.stringify({ input_tokens: 10 }));
    }
    const asked = JSON.parse(body);
    const results = asked.messages.flatMap((m) => (Array.isArray(m.content) ? m.content : [])).filter((p) => p.type === "tool_result");
    // Side questions (a title for the session) carry no tools.
    const main = Array.isArray(asked.tools) && asked.tools.length > 0;
    let block;
    if (main && results.length < calls.length) {
      block = { type: "tool_use", id: `toolu_${results.length}`, ...calls[results.length] };
    } else {
      block = { type: "text", text: "DONE" };
      if (main) {
        answers.length = 0;
        results.forEach((r, i) => answers.push({
          call: calls[i],
          refused: r.is_error === true,
          answer: typeof r.content === "string" ? r.content : (r.content || []).map((c) => c.text || "").join(""),
        }));
        writeFileSync(answersFile, JSON.stringify({ tools: asked.tools.map((t) => t.name), answers }, null, 1));
      }
    }
    const stop = block.type === "tool_use" ? "tool_use" : "end_turn";
    const message = { id: "msg_pretend", type: "message", role: "assistant", model: asked.model, content: [], stop_reason: null, stop_sequence: null, usage: { input_tokens: 10, output_tokens: 1 } };
    if (!asked.stream) {
      res.writeHead(200, { "content-type": "application/json" });
      return res.end(JSON.stringify({ ...message, content: [block], stop_reason: stop }));
    }
    res.writeHead(200, { "content-type": "text/event-stream" });
    const say = (event) => res.write(`event: ${event.type}\ndata: ${JSON.stringify(event)}\n\n`);
    say({ type: "message_start", message });
    if (block.type === "tool_use") {
      say({ type: "content_block_start", index: 0, content_block: { ...block, input: {} } });
      say({ type: "content_block_delta", index: 0, delta: { type: "input_json_delta", partial_json: JSON.stringify(block.input) } });
    } else {
      say({ type: "content_block_start", index: 0, content_block: { type: "text", text: "" } });
      say({ type: "content_block_delta", index: 0, delta: { type: "text_delta", text: block.text } });
    }
    say({ type: "content_block_stop", index: 0 });
    say({ type: "message_delta", delta: { stop_reason: stop, stop_sequence: null }, usage: { output_tokens: 5 } });
    say({ type: "message_stop" });
    res.end();
  });
});
server.listen(0, "127.0.0.1", () => console.log(server.address().port));
