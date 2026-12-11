// Gateway calls for the Hydro and Forest tabs (sar-gateway/src/hydro.rs).
import { gatewayBase } from './gateway'

export const api = (p, init) => fetch(`${gatewayBase()}${p}`, init).then(async (r) => {
  const text = await r.text()
  let body = null
  try { body = text ? JSON.parse(text) : null } catch { /* plain text */ }
  if (!r.ok) throw new Error(body?.error || text || `${r.status}`)
  return body
})

export const ago = (t) => {
  const m = Math.round((Date.now() / 1000 - t) / 60)
  return m < 1 ? 'just now' : m < 60 ? `${m} min ago` : m < 1440 ? `${Math.round(m / 60)} h ago` : `${Math.round(m / 1440)} d ago`
}
