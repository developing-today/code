// Trusted Node host only. Browser and Roc code can exchange graph.mjs plans
// without receiving process access, file paths or an ambient store.
import { execFile } from 'node:child_process'
import { mkdtemp, readFile, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { isAbsolute, join } from 'node:path'
import { graphPlan, graphQuery } from './graph.mjs'

const validID = /^content\/raw-blake3-256\.[0-9a-f]{64}$/

/** Both paths come from the host, never from a game, graph result or upload. */
export function nativeGraph({ binary, store, allowWrite = false }) {
  if (!isAbsolute(binary) || !isAbsolute(store)) throw new Error('Absolute ID binary and store paths required')

  const run = (args, input) => new Promise((resolve, reject) => {
    const child = execFile(binary, ['graph', '--store', store, ...args],
      { timeout: 20_000, maxBuffer: 2 << 20, encoding: 'utf8', shell: false },
      (error, stdout) => {
        if (error) return reject(error)
        try { resolve(stdout.trim() ? JSON.parse(stdout) : null) }
        catch (parseError) { reject(parseError) }
      })
    child.stdin.on('error', reject)
    child.stdin.end(input === undefined ? undefined : JSON.stringify(input))
  })

  return {
    async read(key) {
      const rows = await run(['query'], graphQuery(key))
      if (!Array.isArray(rows) || rows.length === 0) throw new Error('Sprite unavailable')
      if (rows.length !== 1) throw new Error('Multiple sprite revisions. Select by SHA-256.')
      const id = rows[0]?.sprite
      if (typeof id !== 'string' || !validID.test(id)) throw new Error('Invalid descriptor ID')
      const doc = await run(['show', id])
      if (doc?.id !== id || doc.kind !== 'file' || doc.format !== 'json' ||
        !Number.isSafeInteger(doc.size) || doc.size < 1 || doc.size > 1 << 20 ||
        typeof doc.label !== 'string' || (key.startsWith('sha256:') && key !== doc.label)) {
        throw new Error('Invalid sprite descriptor')
      }
      // id graph get verifies its BLAKE3 content ID and refuses to overwrite.
      const dir = await mkdtemp(join(tmpdir(), 'id-sprite-'))
      try {
        const file = join(dir, 'sprite.json')
        await run(['get', id, file])
        const data = await readFile(file)
        const plan = await graphPlan('verify', data)
        if (doc.label !== plan.operations[1].label || doc.size !== data.length) {
          throw new Error('Sprite hash mismatch')
        }
        return new Uint8Array(data)
      } finally {
        await rm(dir, { recursive: true, force: true })
      }
    },
    async write(name, bytes) {
      if (allowWrite !== true) throw new Error('Graph writes disabled')
      const plan = await graphPlan(name, bytes)
      const result = await run(['apply'], plan)
      if (!Array.isArray(result?.ids) || result.ids.length !== 3 ||
        !result.ids.every(id => typeof id === 'string' && validID.test(id))) {
        throw new Error('Invalid graph receipt')
      }
      return plan.operations[1].label
    },
  }
}
