// NASA Earthdata login state from the gateway (GET /asf/auth-status). The token never comes back.
import { useEffect, useState } from 'react'
import { gatewayBase } from './gateway'

export function useAuth() {
  const [auth, setAuth] = useState(null)
  const load = () => fetch(`${gatewayBase()}/asf/auth-status`).then((r) => r.json()).then(setAuth).catch(() => setAuth({ authenticated: false, offline: true }))
  useEffect(() => { load() }, [])
  return [auth, setAuth, load]
}
