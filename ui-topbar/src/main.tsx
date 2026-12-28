import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import './index.css'
import App from './App.tsx'
import PinnedAppEntry from './PinnedApp.tsx'

const view = new URLSearchParams(window.location.search).get('view')

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    {view === 'pinned' ? <PinnedAppEntry /> : <App />}
  </StrictMode>,
)
