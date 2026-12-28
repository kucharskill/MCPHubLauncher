// Runs the HTTP tests and fails unless every selected test reports a result.
// A test process stopped from outside can exit with code 0 and look successful.
import { readFile } from 'node:fs/promises';
import { run } from 'node:test';
import { spec } from 'node:test/reporters';
import { fileURLToPath } from 'node:url';

const file = fileURLToPath(new URL('./http.test.mjs', import.meta.url));
const pattern = process.argv[2];
const source = await readFile(file, 'utf8');
const missing = new Set([...source.matchAll(/^test\('([^']+)'/gm)]
  .map(match => match[1]).filter(name => !pattern || name.includes(pattern)));
if (!missing.size) throw new Error('No tests selected');

const names = pattern && [new RegExp(pattern.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'))];
const events = run({ files: [file], concurrency: 1, testNamePatterns: names || undefined });
events.on('test:pass', event => missing.delete(event.name));
events.on('test:fail', event => { missing.delete(event.name); process.exitCode = 1; });
events.on('end', () => {
  if (!missing.size) return;
  process.exitCode = 1;
  console.error('Tests stopped before finishing: ' + [...missing].join(', '));
});
events.compose(spec).pipe(process.stdout);
