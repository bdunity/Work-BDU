import { BrowserRouter, Route, Routes } from 'react-router-dom'
import { devUser } from './api/client'
import { BoardPage } from './components/BoardPage'
import { DevLogin } from './components/DevLogin'
import { Home } from './components/Home'
import { Shell } from './components/Shell'

export default function App() {
  if (!devUser()) return <DevLogin />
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
