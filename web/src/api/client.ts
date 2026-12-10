import type { components } from './schema'
import { authMode, idToken, signIn } from '../auth'

export type S = components['schemas']
export type Board = S['Board']
export type BoardDetail = S['BoardDetail']
export type Column = S['Column']
export type Group = S['Group']
export type Item = S['Item']
export type ItemDetail = S['ItemDetail']
export type ItemsPage = S['ItemsPage']
export type User = S['User']
export type WorkspaceTree = S['WorkspaceTree']
export type Notification = S['Notification']
export type Activity = S['Activity']
export type Update = S['Update']
export type ColumnType = S['ColumnType']

const BASE = (import.meta.env.VITE_API_ORIGIN ?? '') + '/v1'

/** En desarrollo la identidad se elige en pantalla; en producción vendrá de Cognito. */
export function devUser(): string | null {
  return localStorage.getItem('bdu.devUser')
}
export function setDevUser(email: string | null) {
  if (email) localStorage.setItem('bdu.devUser', email)
  else localStorage.removeItem('bdu.devUser')
}

export class ApiError extends Error {
  status: number
  constructor(status: number, message: string) {
    super(message)
    this.status = status
  }
}

export async function api<T>(path: string, init: RequestInit & { json?: unknown } = {}): Promise<T> {
  const headers: Record<string, string> = {}
  if (authMode() === 'cognito') {
    const t = idToken()
    if (t) headers['authorization'] = `Bearer ${t}`
  } else {
    const u = devUser()
    if (u) headers['x-user-email'] = u
  }
  let body = init.body
  if (init.json !== undefined) {
    headers['content-type'] = 'application/json'
    body = JSON.stringify(init.json)
  }
  const res = await fetch(BASE + path, { ...init, body, headers: { ...headers, ...(init.headers as object) } })
  if (res.status === 401 && authMode() === 'cognito') {
    await signIn()
  }
  if (!res.ok) {
    let msg = res.statusText
    try {
      msg = (await res.json()).message ?? msg
    } catch {
      /* respuesta sin JSON */
    }
    throw new ApiError(res.status, msg)
  }
  if (res.status === 204) return undefined as T
  return res.json() as Promise<T>
}
