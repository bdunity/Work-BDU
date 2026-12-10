import { useEffect, useState } from 'react'
import { BrowserRouter, Route, Routes } from 'react-router-dom'
import { devUser } from './api/client'
import { authMode, currentSession, loadConfig, signIn } from './auth'
import { BoardPage } from './components/BoardPage'
import { DevLogin } from './components/DevLogin'
import { Home } from './components/Home'
import { Shell } from './components/Shell'

type State = 'loading' | 'signed-in' | 'signed-out' | 'error'

export default function App() {
  const [state, setState] = useState<State>('loading')
  useEffect(() => {
    loadConfig()
      .then(async (cfg) => {
        if (cfg.auth_mode === 'cognito') setState((await currentSession()) ? 'signed-in' : 'signed-out')
        else setState(devUser() ? 'signed-in' : 'signed-out')
      })
      .catch(() => setState('error'))
  }, [])

  if (state === 'loading') return <div className="page-empty">Cargando…</div>
  if (state === 'error') return <div className="page-empty">No se pudo conectar con el servidor. Intenta de nuevo en un momento.</div>
  if (state === 'signed-out') return authMode() === 'cognito' ? <SignIn /> : <DevLogin />
  return (
    <BrowserRouter>
      <Routes>
        <Route element={<Shell />}>
          <Route index element={<Home />} />
          <Route path="/b/:boardId" element={<BoardPage />} />
        </Route>
      </Routes>
    </BrowserRouter>
  )
}

function SignIn() {
  return (
    <div className="login">
      <form onSubmit={(e) => { e.preventDefault(); signIn() }}>
        <div className="brand"><span className="logo">BDU</span><span className="brand-text"><strong>Work</strong><small>Unidad de Desarrollo de Negocio</small></span></div>
        <p className="muted">Entra con tu correo de BDU o con el correo con el que te invitaron.</p>
        <button className="btn primary big" type="submit">Iniciar sesión</button>
      </form>
    </div>
  )
}
