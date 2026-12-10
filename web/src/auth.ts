import { UserManager, WebStorageStateStore, type User as OidcUser } from 'oidc-client-ts'

/** Configuración pública que entrega la API en /config. */
export type AppConfig = {
  auth_mode: 'dev' | 'cognito'
  cognito: { user_pool_id?: string; client_id?: string; domain?: string }
}

let manager: UserManager | null = null
let config: AppConfig | null = null
let current: OidcUser | null = null

export async function loadConfig(): Promise<AppConfig> {
  const base = import.meta.env.VITE_API_ORIGIN ?? ''
  const res = await fetch(`${base}/config`)
  config = (await res.json()) as AppConfig
  if (config.auth_mode === 'cognito') {
    const { user_pool_id, client_id } = config.cognito
    const region = user_pool_id!.split('_')[0]
    manager = new UserManager({
      authority: `https://cognito-idp.${region}.amazonaws.com/${user_pool_id}`,
      client_id: client_id!,
      redirect_uri: `${location.origin}/auth/callback`,
      post_logout_redirect_uri: location.origin,
      response_type: 'code',
      scope: 'openid email profile',
      automaticSilentRenew: true,
      userStore: new WebStorageStateStore({ store: window.localStorage }),
    })
    manager.events.addUserLoaded((u) => { current = u })
    manager.events.addUserUnloaded(() => { current = null })
  }
  return config
}

export const authMode = () => config?.auth_mode ?? 'dev'

/** Devuelve la sesión vigente (o null si hay que iniciar sesión). Atiende el regreso de Cognito. */
export async function currentSession(): Promise<OidcUser | null> {
  if (!manager) return null
  if (location.pathname === '/auth/callback') {
    const u = await manager.signinRedirectCallback()
    const back = (u.state as string | undefined) ?? '/'
    history.replaceState(null, '', back)
    current = u
    return u
  }
  const u = await manager.getUser()
  if (u && !u.expired) {
    current = u
    return u
  }
  if (u?.refresh_token) {
    try {
      current = await manager.signinSilent()
      return current
    } catch {
      /* la sesión ya no es válida */
    }
  }
  return null
}

export function signIn() {
  return manager?.signinRedirect({ state: location.pathname + location.search, extraQueryParams: { lang: 'es' } })
}

export async function signOut() {
  if (!manager || !config) return
  await manager.removeUser()
  const domain = config.cognito.domain
  if (domain) {
    location.href = `https://${domain}/logout?client_id=${config.cognito.client_id}&logout_uri=${encodeURIComponent(location.origin)}`
  } else {
    location.reload()
  }
}

/** ID token para la API (lleva el correo y el nombre de la persona). */
export function idToken(): string | null {
  return current?.id_token ?? null
}
