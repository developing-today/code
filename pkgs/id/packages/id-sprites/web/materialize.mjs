// Usage: node web/materialize.mjs --as NAME [--pin SHA256] SOURCE
// SOURCE = --file FILE | --plan PLAN | --url HTTPS_URL (requires --pin) |
//          --graph NAME_OR_DIGEST --id ABSOLUTE_BINARY --store ABSOLUTE_STORE
// No repeat flags, positionals or --flag=value. Reject bad arguments before
// any source access, including imports of the gallery and graph adapters.
import { isAbsolute } from 'node:path'
import { webcrypto } from 'node:crypto'
import { open } from 'node:fs/promises'

function usage(message) {
  console.error(message)
  process.exit(2)
}

const args = process.argv.slice(2)
const flags = new Set(['--as', '--file', '--plan', '--url', '--graph', '--id', '--store', '--pin'])
const options = new Map()
for (let i = 0; i < args.length; i += 2) {
  const flag = args[i]
  if (!flags.has(flag)) usage('Unknown argument: ' + flag)
  if (options.has(flag)) usage('Repeated argument: ' + flag)
  const value = args[i + 1]
  if (!value || value.startsWith('-')) usage('Missing value for ' + flag)
  options.set(flag, value)
}
const names = ['--file', '--plan', '--url', '--graph'].filter(flag => options.has(flag))
if (names.length !== 1) usage('Choose exactly one of --file, --plan, --url and --graph')
const source = names[0]
const value = options.get(source)
const name = options.get('--as')
const pin = options.get('--pin')
const binary = options.get('--id')
const store = options.get('--store')
if (!name || !/^[A-Za-z0-9][A-Za-z0-9._/-]{0,159}$/.test(name) ||
  name.split('/').some(s => !s || s === '.' || s === '..')) usage('Expected --as with a valid Roc sprite name')
if (pin && !/^(sha256:)?[a-f0-9]{64}$/.test(pin)) usage('Invalid --pin digest')
if (source === '--graph') {
  if (!isAbsolute(binary ?? '') || !isAbsolute(store ?? '')) usage('Expected absolute --id and --store for --graph')
} else if (binary || store) usage('--id and --store require --graph')
if (source === '--url') {
  let url
  try { url = new URL(value) } catch { usage('Invalid --url') }
  if (url.protocol !== 'https:' || url.username || url.password || !pin) usage('--url requires HTTPS without credentials and --pin')
}

async function local(path, maxBytes) {
  const file = await open(path, 'r')
  try {
    const stat = await file.stat()
    if (!stat.isFile() || stat.size > maxBytes) throw new Error('Expected a regular file up to 8 MiB')
    return await file.readFile()
  } finally {
    await file.close()
  }
}

globalThis.crypto ??= webcrypto
const { Library, encode, maxBytes } = await import('./assets.mjs')
let input
if (source === '--graph') {
  const { nativeGraph } = await import('./native-graph.mjs')
  input = await nativeGraph({ binary, store }).read(value)
} else if (source === '--plan') {
  const { graphReader } = await import('./graph.mjs')
  const plan = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(await local(value, maxBytes)))
  input = await graphReader(plan)(plan.operations[0].label)
} else if (source === '--file') {
  input = await local(value, maxBytes)
}
const descriptor = source === '--url' ? { source: 'url', key: value } : { source: 'bytes', key: input }
const sprite = await new Library().resolve({ ...descriptor, pin, name })
process.stdout.write(encode(sprite))
