// A small MCP server. Tests import its handler or start it through the launcher.
// The space in the file name checks that startup arguments stay separate.
import { createServer } from 'node:http';

export const modern = '2026-07-28';
export const legacy = '2025-11-25';
export const info = { name: 'test-client', version: '1.0.0' };

export function catalogResponse(name) {
  const tools = [name, 'other'].map(name => ({
    name, title: 'Test tool', description: 'Fixture description',
    inputSchema: { type: 'object', properties: { text: { type: 'string' } }, required: ['text'] },
    annotations: { readOnlyHint: true },
  }));
  return { resultType: 'complete', tools, ttlMs: 0, cacheScope: 'private' };
}

export async function respond(req, res) {
  if (req.method !== 'POST') return res.writeHead(405).end();
  const chunks = [];
  for await (const chunk of req) chunks.push(chunk);
  const { id, method } = JSON.parse(Buffer.concat(chunks).toString());
  if (id === undefined) return res.writeHead(202).end();
  const result = method === 'tools/list' ? catalogResponse('probe') : {
    resultType: 'complete', protocolVersion: legacy, supportedVersions: [modern],
    capabilities: { tools: {} }, serverInfo: info, ttlMs: 0, cacheScope: 'private',
  };
  res.writeHead(200, { 'Content-Type': 'application/json' }).end(JSON.stringify({ jsonrpc: '2.0', id, result }));
}

if (import.meta.main) {
  const server = createServer(respond);
  setTimeout(() => server.listen(Number(process.env.PORT), '127.0.0.1'), 300);
  setTimeout(() => process.exit(), 90000).unref();
}
