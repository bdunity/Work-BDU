import { useState } from 'react'
import { setDevUser } from '../api/client'

/** Entrada de desarrollo: en producción esto lo reemplaza el inicio de sesión con Cognito. */
export function DevLogin() {
  const [email, setEmail] = useState('')
  return (
    <div className="login">
      <form
        onSubmit={(e) => {
          e.preventDefault()
          if (email.includes('@')) {
            setDevUser(email.trim().toLowerCase())
            location.reload()
          }
        }}
      >
        <div className="brand"><span className="logo">BDU</span><span className="brand-text"><strong>Work</strong><small>Unidad de Desarrollo de Negocio</small></span></div>
        <p className="muted">Entorno de desarrollo. Escribe el correo con el que quieres entrar.</p>
        <input autoFocus type="email" placeholder="tu@bdunity.com" value={email} onChange={(e) => setEmail(e.target.value)} />
        <button className="btn primary" type="submit">Entrar</button>
      </form>
    </div>
  )
}
